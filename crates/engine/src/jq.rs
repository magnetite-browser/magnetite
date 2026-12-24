//! `jq` filters for the JSON viewer, run with jaq (a jq in Rust). Runs in
//! the page's own process (`json_viewer.rs`): a filter gets a text and gives
//! one back, and reaches nothing else, neither files nor the environment.
//!
//! A filter can run forever or call itself without end, and a thread cannot
//! be stopped from outside. So every definition, jq's own included, first
//! calls `__tick`, which ends the run once it took too long or went too deep.

use std::any::Any;
use std::cell::Cell;
use std::fmt::{self, Write};
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::time::{Duration, Instant};

use jaq_core::compile::{Compiler, Undefined};
use jaq_core::load::lex::StrPart;
use jaq_core::load::parse::{BinaryOp, Def, Pattern, Term};
use jaq_core::load::{self, Arena, File, Loader};
use jaq_core::path::Part;
use jaq_core::{Ctx, Vars, data, native};
use jaq_json::{Val, read};

type Data = data::JustLut<Val>;

const TIME: Duration = Duration::from_secs(10);
/// Of address space: only what a run uses is taken from memory.
const STACK: usize = 256 << 20;
/// Leaves room for what jaq does between two ticks.
const DEEPEST: usize = STACK / 4 * 3;
/// Of the results' text, in bytes.
const LARGEST: usize = 64 << 20;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Answer {
    /// The results, as the text of a JSON array.
    Results(String),
    /// What is wrong with the filter, or went wrong in it: jaq's words, in
    /// English.
    Error(String),
    TooLong,
    TooDeep,
    TooLarge,
}

/// Why `__tick` ended a run.
#[derive(Clone, Copy)]
enum Stop {
    TooLong,
    TooDeep,
}

thread_local! {
    /// Of the run on this thread: when it has to end, and where its stack
    /// starts.
    static LIMITS: Cell<Option<(Instant, usize)>> = const { Cell::new(None) };
}

/// Run `filter` on the JSON `text` on a thread of its own, which calls `done`.
pub(crate) fn start(filter: String, text: String, done: impl FnOnce(Answer) + Send + 'static) {
    start_for(TIME, filter, text, done);
}

fn start_for(
    time: Duration,
    filter: String,
    text: String,
    done: impl FnOnce(Answer) + Send + 'static,
) {
    let run = move || {
        LIMITS.set(Some((Instant::now() + time, stack_position())));
        let answer = catch_unwind(AssertUnwindSafe(|| run(&filter, &text)));
        done(answer.unwrap_or_else(|why| stopped(why.as_ref())));
    };
    // Without a thread `done` is dropped, and the viewer shows no answer:
    // the process is out of memory then.
    let _ = std::thread::Builder::new()
        .name("jq".into())
        .stack_size(STACK)
        .spawn(run);
}

fn stopped(why: &(dyn Any + Send)) -> Answer {
    match why.downcast_ref() {
        Some(Stop::TooLong) => Answer::TooLong,
        Some(Stop::TooDeep) => Answer::TooDeep,
        None => Answer::Error("the filter failed".into()),
    }
}

/// Roughly how far the stack has grown, as an address.
#[inline(never)]
fn stack_position() -> usize {
    let here = 0u8;
    std::ptr::from_ref(std::hint::black_box(&here)).addr()
}

/// End the run if it is over its limits. By unwinding: a jq error could be
/// caught by the filter's own `try`.
fn tick() {
    let Some((end, start)) = LIMITS.get() else {
        return;
    };
    if start.abs_diff(stack_position()) > DEEPEST {
        resume_unwind(Box::new(Stop::TooDeep));
    }
    if Instant::now() >= end {
        resume_unwind(Box::new(Stop::TooLong));
    }
}

fn run(filter: &str, text: &str) -> Answer {
    let input = match read::parse_single(text.as_bytes()) {
        Ok(input) => input,
        Err(e) => return Answer::Error(e.to_string()),
    };
    let filter = match compile(filter) {
        Ok(filter) => filter,
        Err(e) => return Answer::Error(e),
    };
    let ctx = Ctx::<Data>::new(&filter.lut, Vars::new([]));
    let mut results = Results(String::from("["));
    for (i, result) in filter.id.run((ctx, input)).enumerate() {
        tick();
        let value = match result.map_err(jaq_core::Exn::get_err) {
            Ok(value) => value,
            Err(Ok(e)) => return Answer::Error(e.to_string()),
            // `halt`: the results so far are all there are.
            Err(Err(_)) => break,
        };
        let comma = if i == 0 { "" } else { "," };
        if write!(results, "{comma}{value}").is_err() {
            return Answer::TooLarge;
        }
    }
    results.0.push(']');
    Answer::Results(results.0)
}

/// The results' text, which refuses to grow past `LARGEST`.
struct Results(String);

impl Write for Results {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        if self.0.len() + s.len() > LARGEST {
            return Err(fmt::Error);
        }
        self.0.push_str(s);
        Ok(())
    }
}

/// The compiled `filter`, or what is wrong with it.
fn compile(filter: &str) -> Result<jaq_core::compile::Filter<jaq_core::Native<Data>>, String> {
    // Loaded once only for its errors, which `load::parse` keeps to itself.
    let arena = Arena::default();
    let file = File {
        code: filter,
        path: (),
    };
    if let Err(errors) = Loader::new([]).load(&arena, file) {
        return Err(errors
            .first()
            .map_or_else(String::new, |(_, e)| load_error(e)));
    }
    let mut body = load::parse(filter, |p| p.term()).ok_or("the filter failed")?;
    limit(&mut body, true);

    // jaq's `range` counts without calling a definition: one around it ticks.
    let range = load::parse(
        "def range($from; $to; $by): __range($from; $to; $by) | __tick as $x | .;",
        |p| p.defs(),
    )
    .unwrap_or_default();
    let own = jaq_core::defs()
        .chain(jaq_std::defs())
        .chain(jaq_json::defs())
        .map(|mut def| {
            limit_def(&mut def, false);
            def
        });
    let filter = Def {
        name: "__filter",
        args: Vec::new(),
        body,
    };
    let defs = range.into_iter().chain(own).chain([filter]);

    let funs = jaq_core::funs::<Data>()
        .chain(jaq_std::funs())
        .chain(jaq_json::funs())
        // The page must not learn the user's environment.
        .filter(|(name, ..)| *name != "env")
        .map(|(name, args, f)| (if name == "range" { "__range" } else { name }, args, f))
        .chain([native::run::<Data>(("__tick", native::v(0), |cv| {
            tick();
            native::bome(Ok(cv.1))
        }))]);

    let main = File {
        code: "__filter",
        path: (),
    };
    let modules = Loader::new(defs)
        .load(&arena, main)
        .map_err(|_| "the filter failed")?;
    Compiler::default()
        .with_funs(funs)
        .compile(modules)
        .map_err(|errors| {
            let undefined = errors.iter().flat_map(|(_, errors)| errors).next();
            undefined.map_or_else(String::new, |(name, kind)| match kind {
                Undefined::Filter(arity) => format!("{name}/{arity} is not defined"),
                _ => format!("{name} is not defined"),
            })
        })
}

fn load_error(error: &load::Error<&str>) -> String {
    let (expected, found) = match error {
        load::Error::Io(errors) => {
            return errors.first().map_or_else(String::new, |(_, e)| e.clone());
        }
        load::Error::Lex(errors) => match errors.first() {
            Some((expected, found)) => (expected.as_str(), *found),
            None => return String::new(),
        },
        load::Error::Parse(errors) => match errors.first() {
            Some((expected, found)) => (expected.as_str(), *found),
            None => return String::new(),
        },
    };
    let found: String = found.chars().take(20).collect();
    if found.is_empty() {
        format!("expected {expected} at the end")
    } else {
        format!("expected {expected} at: {found}")
    }
}

/// `term`, after a `__tick`. As a variable's value, so that it changes
/// neither the input nor what `path` and `|=` make of `term`.
fn ticked(term: &mut Term<&str>) {
    let body = Box::new(std::mem::take(term));
    let tick = Box::new(Term::Call("__tick", Vec::new()));
    let once = BinaryOp::Pipe(Some(Pattern::Var("$__tick")));
    *term = Term::BinOp(tick, once, body);
}

fn limit_def(def: &mut Def<&str>, pipes: bool) {
    limit(&mut def.body, pipes);
    ticked(&mut def.body);
}

/// Put a `__tick` into every definition in `term`; with `pipes`, also after
/// every `|`, where nested loops over a big document spend their time.
fn limit(term: &mut Term<&str>, pipes: bool) {
    let mut each = |term: &mut Term<&str>| limit(term, pipes);
    match term {
        Term::Id
        | Term::Recurse
        | Term::Num(_)
        | Term::Arr(None)
        | Term::Break(_)
        | Term::Var(_) => {}
        Term::Str(_, parts) => {
            for part in parts {
                if let StrPart::Term(term) = part {
                    each(term);
                }
            }
        }
        Term::Arr(Some(term)) | Term::Neg(term) | Term::Label(_, term) => each(term),
        Term::Obj(entries) => {
            for (key, value) in entries {
                each(key);
                value.iter_mut().for_each(&mut each);
            }
        }
        Term::BinOp(left, op, right) => {
            each(left);
            each(right);
            if let BinaryOp::Pipe(pattern) = op {
                if let Some(pattern) = pattern {
                    limit_pattern(pattern, pipes);
                }
                if pipes {
                    ticked(right);
                }
            }
        }
        Term::Fold(_, over, pattern, terms) => {
            each(over);
            terms.iter_mut().for_each(&mut each);
            limit_pattern(pattern, pipes);
        }
        Term::TryCatch(term, catch) => {
            each(term);
            if let Some(catch) = catch {
                each(catch);
            }
        }
        Term::IfThenElse(cases, otherwise) => {
            for (condition, then) in cases {
                each(condition);
                each(then);
            }
            if let Some(otherwise) = otherwise {
                each(otherwise);
            }
        }
        Term::Def(defs, term) => {
            each(term);
            for def in defs {
                limit_def(def, pipes);
            }
        }
        Term::Call(_, terms) => terms.iter_mut().for_each(each),
        Term::Path(term, path) => {
            each(term);
            for (part, _) in &mut path.0 {
                match part {
                    Part::Index(term) => each(term),
                    Part::Range(from, to) => from.iter_mut().chain(to).for_each(&mut each),
                }
            }
        }
    }
}

fn limit_pattern(pattern: &mut Pattern<&str>, pipes: bool) {
    match pattern {
        Pattern::Var(_) => {}
        Pattern::Arr(patterns) => patterns.iter_mut().for_each(|p| limit_pattern(p, pipes)),
        Pattern::Obj(entries) => {
            for (key, pattern) in entries {
                limit(key, pipes);
                limit_pattern(pattern, pipes);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer_in(time: Duration, filter: &str, text: &str) -> Answer {
        let (send, receive) = std::sync::mpsc::channel();
        start_for(time, filter.into(), text.into(), move |answer| {
            let _ = send.send(answer);
        });
        receive.recv().expect("an answer")
    }

    fn answer(filter: &str, text: &str) -> Answer {
        answer_in(TIME, filter, text)
    }

    #[test]
    fn filters_give_their_results() {
        let people = r#"[{"id":1,"name":"alice"},{"id":2,"name":"bob"}]"#;
        for (filter, text, results) in [
            (
                r#".[] | select(.name == "bob")"#,
                people,
                r#"[{"id":2,"name":"bob"}]"#,
            ),
            ("map(.id) | add", people, "[3]"),
            (".[].id", people, "[1,2]"),
            (".[] | select(.id > 5)", people, "[]"),
            ("[limit(3; repeat(1))]", "null", "[[1,1,1]]"),
            ("[range(0; 6; 2)], [range(2)]", "null", "[[0,2,4],[0,1]]"),
            ("1, halt, 2", "null", "[1]"),
            // The ticks leave paths and updates as they are.
            ("[paths]", r#"{"a":[1]}"#, r#"[[["a"],["a",0]]]"#),
            (
                "(.. | numbers) |= . + 1",
                r#"{"a":[1,{"b":2}]}"#,
                r#"[{"a":[2,{"b":3}]}]"#,
            ),
            ("def f: .[0] | .a; path(f)", "null", r#"[[0,"a"]]"#),
            // Numbers no f64 holds keep their digits.
            (
                ".",
                "[12345678901234567890123,1.10]",
                "[[12345678901234567890123,1.10]]",
            ),
        ] {
            assert_eq!(
                answer(filter, text),
                Answer::Results(results.into()),
                "{filter}"
            );
        }
    }

    #[test]
    fn wrong_filters_say_what_is_wrong() {
        for (filter, says) in [
            ("", "expected term"),
            (".a |", "expected term"),
            ("[1", "closing bracket"),
            ("nope(1)", "nope/1 is not defined"),
            ("$x", "$x is not defined"),
            (".a", "cannot index"),
            (r#"include "a"; ."#, "not supported"),
            ("env", "env/0 is not defined"),
            ("$ENV", "$ENV is not defined"),
        ] {
            let Answer::Error(error) = answer(filter, "[1]") else {
                panic!("{filter} has no error");
            };
            assert!(error.contains(says), "{filter}: {error}");
        }
    }

    #[test]
    fn a_filter_without_end_is_stopped() {
        for filter in [
            "last(repeat(1))",
            "last(range(infinite))",
            "def f: f; f",
            "[.[] | range(infinite) | empty]",
            "last(.[] | recurse(.))",
            "until(false; .)",
        ] {
            assert_eq!(
                answer_in(Duration::from_millis(100), filter, "[1]"),
                Answer::TooLong,
                "{filter}"
            );
        }
        // A `try` of the filter's own does not catch it.
        for filter in ["def f: 1 + f; f", "def f: try f catch f; f"] {
            assert_eq!(answer(filter, "[1]"), Answer::TooDeep, "{filter}");
        }
        assert_eq!(
            answer(r#""0123456789" * 1000000 | repeat(.)"#, "[1]"),
            Answer::TooLarge
        );
    }
}

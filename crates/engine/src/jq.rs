//! `jq` filters for the JSON viewer, run with jaq (a jq in Rust). Runs in
//! the page's own process (`json_viewer.rs`): a filter gets a text and gives
//! one back, and reaches nothing else, neither files nor the environment.
//!
//! A filter can run forever or call itself without end, and a thread cannot
//! be stopped from outside. So every definition, jq's own included, first
//! calls `TICK`, which ends the run once it took too long or went too deep.
//! In the user's filter so does whatever gives several values (`.[]`, `..`,
//! `,`): loops within loops start the inner one again and again.

use std::any::Any;
use std::cell::OnceCell;
use std::fmt::{self, Write};
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use jaq_core::compile::{Compiler, Undefined};
use jaq_core::load::lex::StrPart;
use jaq_core::load::parse::{BinaryOp, Def, Pattern, Term};
use jaq_core::load::{self, Arena, File, Loader};
use jaq_core::path::Part;
use jaq_core::{Ctx, Vars, data, native};
use jaq_json::{Val, read};

// Names no filter can write, so that none can call or shadow them.
const TICK: &str = "!tick";
const TICKED: &str = "$!ticked";
const RANGE: &str = "!range";

type Data = data::JustLut<Val>;

const TIME: Duration = Duration::from_secs(10);
/// Of address space: only what a run uses is taken from memory.
const STACK: usize = 256 << 20;
/// Leaves room for what jaq does between two ticks.
const DEEPEST: usize = STACK / 4 * 3;
/// Of the results' text, in bytes.
const LARGEST: usize = 64 << 20;
/// Of the document's objects and arrays in each other: reading it takes stack.
const NESTED: usize = 10_000;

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

/// Why `tick` ended a run.
#[derive(Clone, Copy)]
enum Stop {
    TooLong,
    TooDeep,
}

struct Limits {
    end: Instant,
    /// Where the thread's stack starts.
    stack: usize,
    unwanted: Arc<AtomicBool>,
}

thread_local! {
    /// Of the run on this thread.
    static LIMITS: OnceCell<Limits> = const { OnceCell::new() };
}

/// A run. Dropped, it ends soon, and what it answers means nothing.
pub(crate) struct Run(Arc<AtomicBool>);

impl Drop for Run {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// Run `filter` on the JSON `text` on a thread of its own, which calls `done`.
/// Without a thread, `done` is called at once.
pub(crate) fn start(
    filter: String,
    text: String,
    done: impl FnOnce(Answer) + Send + 'static,
) -> Run {
    start_for(TIME, filter, text, done)
}

fn start_for<F: FnOnce(Answer) + Send + 'static>(
    time: Duration,
    filter: String,
    text: String,
    done: F,
) -> Run {
    let unwanted = Arc::new(AtomicBool::new(false));
    let limits = Limits {
        end: Instant::now() + time,
        stack: 0,
        unwanted: unwanted.clone(),
    };
    // `done` follows once there is a thread: one that cannot start drops
    // all it was given.
    let (hand, take) = mpsc::channel::<F>();
    let run = move || {
        let stack = stack_position();
        LIMITS.with(|l| drop(l.set(Limits { stack, ..limits })));
        let answer = catch_unwind(AssertUnwindSafe(|| run(&filter, &text)));
        let answer = answer.unwrap_or_else(|why| stopped(why.as_ref()));
        if let Ok(done) = take.recv() {
            done(answer);
        }
    };
    let thread = std::thread::Builder::new()
        .name("jq".into())
        .stack_size(STACK)
        .spawn(run);
    match thread {
        Ok(_) => drop(hand.send(done)),
        Err(e) => done(Answer::Error(e.to_string())),
    }
    Run(unwanted)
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
    LIMITS.with(|limits| {
        let Some(limits) = limits.get() else { return };
        if limits.stack.abs_diff(stack_position()) > DEEPEST {
            resume_unwind(Box::new(Stop::TooDeep));
        }
        if limits.unwanted.load(Ordering::Relaxed) || Instant::now() >= limits.end {
            resume_unwind(Box::new(Stop::TooLong));
        }
    });
}

/// Whether objects and arrays in `json` go deeper than `NESTED`.
fn too_nested(json: &str) -> bool {
    let (mut depth, mut in_string, mut escaped) = (0_usize, false, false);
    for byte in json.bytes() {
        match byte {
            _ if escaped => escaped = false,
            b'\\' if in_string => escaped = true,
            b'"' => in_string = !in_string,
            _ if in_string => {}
            b'[' | b'{' => {
                depth += 1;
                if depth > NESTED {
                    return true;
                }
            }
            b']' | b'}' => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    false
}

fn run(filter: &str, text: &str) -> Answer {
    if too_nested(text) {
        return Answer::TooDeep;
    }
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
    if results.write_str("]").is_err() {
        return Answer::TooLarge;
    }
    Answer::Results(results.0)
}

/// The results' text, which refuses to grow past `LARGEST`.
struct Results(String);

impl Write for Results {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        // A result can be deeper than the document.
        tick();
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
    let args = vec!["$from", "$to", "$by"];
    let count = Term::Call(RANGE, args.iter().copied().map(Term::Var).collect());
    let mut each = Term::Id;
    ticked(&mut each);
    let range = Def {
        name: "range",
        args,
        body: Term::BinOp(Box::new(count), BinaryOp::Pipe(None), Box::new(each)),
    };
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
    let defs = std::iter::once(range).chain(own).chain([filter]);

    let funs = jaq_core::funs::<Data>()
        .chain(jaq_std::funs())
        .chain(jaq_json::funs())
        // The page must not learn the user's environment.
        .filter(|(name, ..)| *name != "env")
        .map(|(name, args, f)| (if name == "range" { RANGE } else { name }, args, f))
        .chain([native::run::<Data>((TICK, native::v(0), |cv| {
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

/// `term`, after a `TICK`. As a variable's value, so that it changes
/// neither the input nor what `path` and `|=` make of `term`.
fn ticked(term: &mut Term<&str>) {
    let body = Box::new(std::mem::take(term));
    let tick = Box::new(Term::Call(TICK, Vec::new()));
    let once = BinaryOp::Pipe(Some(Pattern::Var(TICKED)));
    *term = Term::BinOp(tick, once, body);
}

fn limit_def(def: &mut Def<&str>, several: bool) {
    limit(&mut def.body, several);
    ticked(&mut def.body);
}

/// Put a `TICK` into every definition in `term`; with `several`, also before
/// all that gives several values.
fn limit(term: &mut Term<&str>, several: bool) {
    let mut each = |term: &mut Term<&str>| limit(term, several);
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
            if let BinaryOp::Pipe(Some(pattern)) = op {
                limit_pattern(pattern, several);
            }
        }
        Term::Fold(_, over, pattern, terms) => {
            each(over);
            terms.iter_mut().for_each(&mut each);
            limit_pattern(pattern, several);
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
                limit_def(def, several);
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
    if several
        && matches!(
            term,
            Term::Recurse | Term::Path(..) | Term::BinOp(_, BinaryOp::Comma, _)
        )
    {
        ticked(term);
    }
}

fn limit_pattern(pattern: &mut Pattern<&str>, several: bool) {
    match pattern {
        Pattern::Var(_) => {}
        Pattern::Arr(patterns) => patterns.iter_mut().for_each(|p| limit_pattern(p, several)),
        Pattern::Obj(entries) => {
            for (key, pattern) in entries {
                limit(key, several);
                limit_pattern(pattern, several);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer_in(time: Duration, filter: &str, text: &str) -> Answer {
        let (send, receive) = mpsc::channel();
        let _run = start_for(time, filter.into(), text.into(), move |answer| {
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
            ("del(.a, .b)", r#"{"a":1,"b":2,"c":3}"#, r#"[{"c":3}]"#),
            (
                "(.a, .b[]) |= 0",
                r#"{"a":1,"b":[2,3]}"#,
                r#"[{"a":0,"b":[0,0]}]"#,
            ),
            (".[] += 1", "[1,2]", "[[2,3]]"),
            (
                r#"{a: .[0], ("b", "c"): 1}"#,
                "[7]",
                r#"[{"a":7,"b":1},{"a":7,"c":1}]"#,
            ),
            ("42 as $__tick | $__tick", "null", "[42]"),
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
            ("__range(0; 1; 0)", "__range/3 is not defined"),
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
            "reduce range(0; 1; 0) as $x (null; .)",
            "[range(3000)] | [.[] + .[] + .[]] | length",
            "[range(3000)] | [.[] as $a | .[] as $b | .[] | select(false)]",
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

    #[test]
    fn deep_values_do_not_overflow_the_stack() {
        let nested = |n: usize| "[".repeat(n) + &"]".repeat(n);
        assert_eq!(
            answer("length", &nested(NESTED)),
            Answer::Results("[1]".into())
        );
        assert_eq!(answer("length", &nested(1_000_000)), Answer::TooDeep);
        // Brackets in a string nest nothing.
        let text = format!(r#""\\\"{}""#, "[".repeat(NESTED + 1));
        assert_eq!(
            answer("length > 0", &text),
            Answer::Results("[true]".into())
        );
    }

    #[test]
    fn a_dropped_run_ends() {
        let (send, receive) = mpsc::channel();
        let run = start("last(repeat(1))".into(), "1".into(), move |answer| {
            let _ = send.send(answer);
        });
        drop(run);
        // Long before `TIME`.
        assert!(receive.recv_timeout(TIME / 2).is_ok());
    }
}

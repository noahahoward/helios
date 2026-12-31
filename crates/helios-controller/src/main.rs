//! Runs one script that a model wrote, and nothing else. It is a program of its own because no script engine can end every
//! script from inside: `new Array(4294967295).indexOf(1)` keeps QuickJS busy for minutes without ever asking whether it may go
//! on. A program can always be ended.
//!
//! The script has only the functions Helios names in the first line. Each call becomes a line on the output, the answer is the
//! next line of the input. Whether anything is done is decided by Helios, never here.
//!
//!   Helios: {"script":"…","functions":["see","press",…]}    here: {"ready":true} or {"failed":"…"}
//!   Helios: {"go":true}                                      here: {"ask":"press","with":["left"]}
//!   Helios: {"value":…} or {"error":"…"}                     here: … at the end {"ended":true} or {"failed":"…"}
use helios_core::Json;
use rquickjs::{CatchResultExt, Context, Ctx, Exception, Function, Runtime, Value, context::intrinsic};
use std::{
    cell::RefCell,
    io::{BufRead, Write},
    process,
    rc::Rc,
    sync::mpsc::{Receiver, channel},
    thread,
};

const MEMORY: usize = 64 << 20;
const STACK: usize = 1 << 20;
/// Makes the functions. It keeps what it needs to itself, so a script can change what it likes without reaching `ask`.
const FUNCTIONS: &str = r#"(ask, names) => {
    const { parse, stringify } = JSON;
    delete globalThis.Atomics; // comes with the number lists, and one of its functions waits for other threads
    delete globalThis.SharedArrayBuffer;
    for (const name of names) globalThis[name] = (...given) => {
        const answer = parse(ask(name, stringify(given)));
        if ("error" in answer) throw new Error(answer.error);
        return answer.value;
    };
}"#;

fn main() {
    let (send, lines) = channel();
    let worker = thread::Builder::new().stack_size(4 * STACK).spawn(move || {
        let last = run(lines);
        say(&last);
        process::exit(0);
    });
    if worker.is_ok() {
        // The end of the input means that Helios has let go. Then everything ends, whatever the script is doing.
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            if send.send(line).is_err() {
                break;
            }
        }
    }
    process::exit(0);
}

fn say(line: &Json) {
    let mut output = std::io::stdout().lock();
    if writeln!(output, "{line}").and_then(|()| output.flush()).is_err() {
        process::exit(0);
    }
}

fn object(name: &str, value: Json) -> Json {
    Json::Object(vec![(name.into(), value)])
}

fn run(lines: Receiver<String>) -> Json {
    let failed = |text: String| object("failed", Json::text(text.lines().take(3).collect::<Vec<_>>().join(" ").chars().take(400).collect::<String>()));
    let first = lines.recv().ok().and_then(|line| Json::parse(line.as_bytes()).ok()).unwrap_or(Json::Null);
    let Some(script) = first.get("script").and_then(Json::as_str) else { return failed("no script".into()) };
    let names: Vec<_> = first.get("functions").and_then(Json::as_list).unwrap_or_default().iter().filter_map(Json::as_str).map(String::from).collect();
    let Ok(runtime) = Runtime::new() else { return failed("no memory".into()) };
    runtime.set_memory_limit(MEMORY);
    runtime.set_max_stack_size(STACK);
    // What is left out: Date and Performance are clocks. Promise is there because the engine crashes at `async` without it.
    let context = Context::builder()
        .with::<intrinsic::Eval>()
        .with::<intrinsic::Json>()
        .with::<intrinsic::RegExp>()
        .with::<intrinsic::RegExpCompiler>()
        .with::<intrinsic::MapSet>()
        .with::<intrinsic::TypedArrays>()
        .with::<intrinsic::Promise>()
        .build(&runtime);
    let Ok(context) = context else { return failed("no memory".into()) };
    let lines = Rc::new(RefCell::new(lines));
    context.with(|ctx| {
        let answers = lines.clone();
        let ask = move |ctx: Ctx, name: String, with: String| -> rquickjs::Result<String> {
            let with = Json::parse(with.as_bytes()).map_err(|_| Exception::throw_message(&ctx, "this cannot be handed over"))?;
            say(&Json::Object(vec![("ask".into(), Json::text(name)), ("with".into(), with)]));
            answers.borrow().recv().map_err(|_| Exception::throw_message(&ctx, "ended"))
        };
        let prepare = || -> rquickjs::Result<Function> {
            let make: Function = ctx.eval(FUNCTIONS)?;
            let _: Value = make.call((Function::new(ctx.clone(), ask)?, names))?;
            // As a function it is read now, so mistakes show before anything begins, and runs only when Helios says so.
            ctx.eval(format!("(function () {{ \"use strict\"; {script}\n}})"))
        };
        let script = match prepare().catch(&ctx) {
            Ok(script) => script,
            Err(problem) => return failed(problem.to_string()),
        };
        say(&object("ready", Json::Bool(true)));
        if lines.borrow().recv().is_err() {
            return Json::Null;
        }
        match script.call::<_, Value>(()).catch(&ctx) {
            Ok(_) => {
                while ctx.execute_pending_job() {} // what comes after an `await`
                object("ended", Json::Bool(true))
            }
            Err(problem) => failed(problem.to_string()),
        }
    })
}

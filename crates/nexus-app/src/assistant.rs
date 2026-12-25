//! The "Ask" assistant: answers questions on a worker thread with `nexus-ai`, using tools over the
//! app's own data. The UI only polls for progress.

use crate::ai_tools::NexusTools;
use crate::pages::navigation::PlannedRoute;
use crossbeam_channel::Receiver;
use nexus_ai::{AiError, Answer, ImageAttachment, ProviderConfig, Remote, Step, ToolHost, ToolSpec, Turn, Usage};
use parking_lot::Mutex;
use serde_json::Value;
use std::hash::{Hash, Hasher};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// One question and its answer.
pub struct Exchange {
    pub question: String,
    /// Display names of images attached to this question.
    pub images: Vec<String>,
    /// None while the assistant is working, and after it was stopped.
    pub answer: Option<Result<String, String>>,
    pub tools: Vec<String>,
    pub usage: Usage,
    /// The commander stopped it before it answered.
    pub stopped: bool,
}

enum Event {
    Step(Step),
    Done(Result<Answer, AiError>, Option<String>),
}

pub struct AssistantService {
    pub exchanges: Vec<Exchange>,
    /// "Searching markets…" while working.
    pub status: Option<String>,
    /// The model that answered last.
    pub model: Option<String>,
    conv: Arc<Mutex<Vec<Turn>>>,
    rx: Option<Receiver<Event>>,
    /// Set to stop the question being answered (a new flag for each question).
    stop_flag: Arc<AtomicBool>,
    /// (provider fingerprint, model) so the model list is fetched once per provider/key.
    resolved: Arc<Mutex<Option<(u64, String)>>>,
    http: reqwest::Client,
}

impl Default for AssistantService {
    fn default() -> Self {
        AssistantService {
            exchanges: Vec::new(),
            status: None,
            model: None,
            conv: Arc::new(Mutex::new(Vec::new())),
            rx: None,
            stop_flag: Arc::default(),
            resolved: Arc::new(Mutex::new(None)),
            http: reqwest::Client::builder().user_agent(concat!("EliteNexus/", env!("CARGO_PKG_VERSION"))).build().unwrap_or_default(),
        }
    }
}

impl AssistantService {
    /// A sample conversation for screenshot runs (`--demo`): long lines, a list and a pending answer.
    pub fn demo() -> Self {
        let mut s = AssistantService { model: Some("gemini-3.5-flash-lite".into()), ..Default::default() };
        s.exchanges.push(Exchange {
            question: "Are you aware of the first footfall status of planets on the route we're planning for exobiology? I need planets where I can find expensive biology that nobody has walked on yet.".into(),
            images: Vec::new(),
            answer: Some(Ok("Yes. The exobiology planner (powered by Spansh) targets bodies that typically carry high-value biology such as **Stratum Tectonicas**, worth about 19 M Cr base or about 95 M Cr with the first-logged bonus.\n\nTo get the ×5 bonus:\n- Pick systems a little off the beaten path, where no commander has stamped their name.\n- When you scan a body with the FSS or DSS, check its footfall status before you land; bodies nobody has walked on in unpopulated systems qualify.\n  - Populated systems never pay the bonus, even when the body shows no footfall.\n\nYour route is loaded on the Navigation page. Happy hunting!".into())),
            tools: vec!["money_routes".into(), "knowledge".into()],
            usage: Usage::default(),
            stopped: false,
        });
        s.exchanges.push(Exchange { question: "Which of those bodies are still unfootfalled?".into(), images: Vec::new(), answer: None, tools: Vec::new(), usage: Usage::default(), stopped: false });
        s.status = Some("Checking the planets…".into());
        // Busy, as while a question runs (a channel nobody sends on, its sender kept so it never reads as closed), so
        // the screenshot shows Stop.
        let (tx, rx) = crossbeam_channel::unbounded();
        std::mem::forget(tx);
        s.rx = Some(rx);
        s
    }

    pub fn busy(&self) -> bool {
        self.rx.is_some()
    }

    /// Stops the question being answered: its answer and a route it was still planning are dropped, and the
    /// conversation stays as it was before it.
    pub fn stop(&mut self) {
        if !self.busy() {
            return;
        }
        self.stop_flag.store(true, Ordering::Relaxed);
        self.rx = None;
        self.status = None;
        if let Some(last) = self.exchanges.last_mut() {
            last.stopped = true;
        }
    }

    /// Starts a new conversation, stopping the question being answered.
    pub fn clear(&mut self) {
        self.stop();
        self.exchanges.clear();
        self.conv.lock().clear();
    }

    pub fn ask(&mut self, question: String, images: Vec<ImageAttachment>, cfg: ProviderConfig, mut tools: NexusTools, context: String, ctx: &egui::Context) {
        let mut question = question.trim().to_string();
        if self.busy() || (question.is_empty() && images.is_empty()) {
            return;
        }
        if question.is_empty() {
            question = "What is shown in this screenshot?".into();
        }
        let image_names: Vec<String> = images.iter().map(|i| i.name.clone()).collect();
        self.exchanges.push(Exchange { question: question.clone(), images: image_names, answer: None, tools: Vec::new(), usage: Usage::default(), stopped: false });
        self.status = Some("Thinking…".into());
        let (tx, rx) = crossbeam_channel::unbounded();
        self.rx = Some(rx);
        self.stop_flag = Arc::default();
        let (conv, resolved, http, ctx, stop) = (self.conv.clone(), self.resolved.clone(), self.http.clone(), ctx.clone(), self.stop_flag.clone());
        let spawned = std::thread::Builder::new().name("assistant".into()).spawn(move || {
            let send = |e: Event| {
                let _ = tx.send(e);
                ctx.request_repaint();
            };
            let rt = tools.rt.clone();
            let fp = fingerprint(&cfg);
            let cached = resolved.lock().as_ref().filter(|(f, _)| *f == fp).map(|(_, m)| m.clone());
            let model = cached.or_else(|| {
                let listed = nexus_ai::list_models(&http, &rt, &cfg).unwrap_or_default();
                let m = nexus_ai::resolve_model(&cfg, &listed)?;
                *resolved.lock() = Some((fp, m.clone()));
                Some(m)
            });
            let Some(model) = model else {
                send(Event::Done(Err(AiError::NoModel), None));
                return;
            };
            let backend = Remote { http: &http, rt: &rt, cfg: &cfg, model: model.clone(), stop: Some(&stop) };
            // The tools plan routes into a slot of their own; `Guarded` passes them on unless the question was stopped.
            let routes = std::mem::take(&mut tools.routes);
            let host = Guarded { tools: &tools, stop: &stop, routes: &routes };
            // Answered on a copy: the conversation is never locked for long, and a stopped question leaves it as it was.
            let mut turns = conv.lock().clone();
            nexus_ai::trim_history(&mut turns, 6);
            let q = nexus_ai::with_context(&context, &question);
            let res = nexus_ai::ask_with_images(&backend, nexus_ai::SYSTEM_PROMPT, &host, &mut turns, q, images, &stop, |s| send(Event::Step(s)));
            {
                let mut conv = conv.lock();
                if stop.load(Ordering::Relaxed) {
                    return; // the commander has moved on: nothing of this question is kept
                }
                *conv = turns;
            }
            if res.is_err() {
                // A wrong model name or key: look the model up again next time.
                *resolved.lock() = None;
            }
            send(Event::Done(res, Some(model)));
        });
        if spawned.is_err() {
            self.rx = None;
            self.status = None;
            if let Some(last) = self.exchanges.last_mut() {
                last.answer = Some(Err("Could not start the assistant.".into()));
            }
        }
    }

    /// Call every frame.
    pub fn poll(&mut self) {
        let Some(rx) = &self.rx else { return };
        let mut done = false;
        loop {
            let e = match rx.try_recv() {
                Ok(e) => e,
                Err(crossbeam_channel::TryRecvError::Empty) => break,
                // The thread ended without an answer (it panicked): say so, rather than "Thinking…" for good.
                Err(crossbeam_channel::TryRecvError::Disconnected) => {
                    if !done && let Some(last) = self.exchanges.last_mut() {
                        last.answer = Some(Err("The assistant stopped unexpectedly (written to nexus.log). Ask again.".into()));
                    }
                    done = true;
                    break;
                }
            };
            match e {
                Event::Step(Step::Thinking) => self.status = Some("Thinking…".into()),
                Event::Step(Step::Tool(name)) => {
                    self.status = Some(crate::ai_tools::working(&name).into());
                    if let Some(last) = self.exchanges.last_mut()
                        && !last.tools.contains(&name)
                    {
                        last.tools.push(name);
                    }
                }
                Event::Done(res, model) => {
                    if model.is_some() {
                        self.model = model;
                    }
                    if let Some(last) = self.exchanges.last_mut() {
                        match res {
                            Ok(a) => {
                                last.answer = Some(Ok(a.text));
                                last.usage = a.usage;
                                last.tools = a.tools_used;
                            }
                            Err(e) => last.answer = Some(Err(friendly(&e))),
                        }
                    }
                    done = true;
                }
            }
        }
        if done {
            self.rx = None;
            self.status = None;
        }
    }
}

/// The tools as one question sees them: a route a tool plans reaches the Navigation page only if the question
/// wasn't stopped while the tool ran.
struct Guarded<'a> {
    tools: &'a NexusTools,
    stop: &'a AtomicBool,
    /// The app's route slot (the tools write to one of their own).
    routes: &'a Mutex<Option<PlannedRoute>>,
}

impl ToolHost for Guarded<'_> {
    fn tools(&self) -> Vec<ToolSpec> {
        self.tools.tools()
    }

    fn call(&self, name: &str, args: &Value) -> Result<Value, String> {
        // A tool that panics answers with an error, as over MCP: the question goes on.
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.tools.call(name, args)))
            .unwrap_or_else(|_| Err(format!("{name} failed inside Elite Nexus (written to nexus.log).")));
        let planned = self.tools.routes.lock().take();
        if let Some(route) = planned
            && !self.stop.load(Ordering::Relaxed)
        {
            *self.routes.lock() = Some(route);
        }
        result
    }
}

fn fingerprint(cfg: &ProviderConfig) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (format!("{:?}", cfg.kind), cfg.base_url(), &cfg.api_key, &cfg.model).hash(&mut h);
    h.finish()
}

fn friendly(e: &AiError) -> String {
    match e {
        e if e.is_auth() => "The model service rejected the API key. Check it with the gear button.".into(),
        AiError::Status { code: 429, .. } => "The model service is busy or the free quota is used up. Try again in a minute.".into(),
        AiError::Status { code: 404, message } => format!("The model service doesn't know that model ({message})."),
        AiError::NoModel => "No model is available for this service.".into(),
        AiError::Http(m) => format!("Can't reach the model service: {m}"),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The assistant's thread ending without an answer (a panic) is an error answer, not "Thinking…" for good.
    #[test]
    fn a_thread_that_ends_without_answering_is_an_error() {
        let mut s = AssistantService::default();
        s.exchanges.push(Exchange { question: "Where to?".into(), images: Vec::new(), answer: None, tools: Vec::new(), usage: Usage::default(), stopped: false });
        let (tx, rx) = crossbeam_channel::unbounded();
        tx.send(Event::Step(Step::Thinking)).ok();
        drop(tx);
        s.rx = Some(rx);
        s.status = Some("Thinking…".into());
        s.poll();
        assert!(!s.busy() && s.status.is_none());
        assert!(matches!(&s.exchanges[0].answer, Some(Err(e)) if e.contains("stopped unexpectedly")));
        // The demo's channel still reads as busy.
        let mut demo = AssistantService::demo();
        demo.poll();
        assert!(demo.busy());
    }
}

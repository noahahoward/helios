//! What another program may have from the model that sees: where in a film something happens. It is the search of the user's own
//! wish, without what belongs to that: no talk is read or changed, the film is not moved, and only a model on this Mac looks,
//! because the user has not said that a film may go anywhere.
use super::{
    Answers,
    moments::{clock, search, whole},
};
use helios_core::{ErrorCode, Json, Problem, Result, StopSignal, StopToken};
use helios_engine::chat::{Form, Message, Speaker};
use std::path::Path;

impl Answers {
    fn moment_of(&self, film: &Path, what: &str, stop: (&StopSignal, StopToken)) -> Result<String> {
        let nothing = || Problem::new(ErrorCode::Unsupported);
        let cinema = self.cinema.as_ref().ok_or_else(nothing)?;
        let engine = self.engines.choose()?;
        if engine.recipient().is_some() || !engine.sees() {
            return Err(Problem::new(ErrorCode::NoModel));
        }
        let reel = cinema.films.open(film, stop)?;
        if !engine.is_ready() {
            engine.get_ready(stop)?;
        }
        let sheets = whole(cinema, &*reel, stop)?;
        let asks = |rules: &str, messages: Vec<Message>, (start, form, schema): (&str, &str, &str)| {
            let messages: Vec<_> = std::iter::once(Message::new(Speaker::System, rules)).chain(messages).collect();
            let form = Form { start: start.into(), rules: form.into(), schema: schema.into() };
            let reply = engine.ask(&messages, 300, &form, stop, &mut |_| ())?.text;
            Json::parse(reply.trim().as_bytes()).map_err(|_| Problem::about(ErrorCode::BadReply, engine.name()))
        };
        let found = search((cinema, &*reel, &sheets), (what, false), &asks, stop)?;
        Ok(match found {
            None => "Helios has looked through the whole film and did not find that.".into(),
            Some(found) => {
                let sure = if found.is_sure { "" } else { " Helios is not sure of it." };
                format!("At {}: {}.{sure}", clock(found.at), helios_actions::text::clean(&found.seen))
            }
        })
    }
}

impl crate::guests::Moments for Answers {
    fn find(&self, film: &Path, what: &str, stop: (&StopSignal, StopToken)) -> std::result::Result<String, String> {
        self.moment_of(film, what, stop).map_err(|problem| match problem.code {
            ErrorCode::NoModel => "This needs a model on this Mac that can see, and none is chosen in Helios.".into(),
            _ => problem.message(),
        })
    }
}

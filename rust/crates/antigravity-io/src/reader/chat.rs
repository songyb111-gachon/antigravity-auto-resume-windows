//! Only the dashboard asks for the transcript's words.
use super::{Desktop, told};
use crate::{
    data::allowed,
    files::{Fault, Stamp, open_growing},
};
use app_antigravity::chat::{self, View};
use app_contract::{error::Read, evidence::Conversation};
use std::io::{Read as _, Seek, SeekFrom};

impl Desktop<'_> {
    pub fn chat_view(&self, conversation: &Conversation) -> Read<View> {
        self.here(conversation.scope())?;
        let id = conversation.id();
        let db = self.summaries()?;
        let summary = db
            .one(id)
            .map_err(told)?
            .ok_or_else(|| told(Fault::NotFound))?;
        let row = summary
            .row
            .as_deref()
            .filter(|row| chat::visible(row))
            .ok_or_else(|| told(Fault::Refused))?;
        let path = self.home.transcript(id);
        let real = match allowed(&path) {
            Err(Fault::NotFound) if crate::files::is_there(&path) == Some(false) => {
                return chat::view(row, &[], false).ok_or_else(|| told(Fault::Malformed));
            }
            result => result.map_err(told)?,
        };
        let mut file = open_growing(&real).map_err(told)?;
        let before = Stamp::of(&file).map_err(told)?;
        for size in [chat::TAIL, chat::MOST] {
            let start = before.length.saturating_sub(size);
            let offset = start.saturating_sub(1);
            let mut bytes = Vec::new();
            file.seek(SeekFrom::Start(offset))
                .map_err(|e| told(e.into()))?;
            (&mut file)
                .take(before.length.saturating_sub(offset))
                .read_to_end(&mut bytes)
                .map_err(|e| told(e.into()))?;
            let view = chat::view(row, &bytes, start > 0).ok_or_else(|| told(Fault::Malformed))?;
            if size == chat::TAIL && start > 0 && !view.begun {
                continue;
            }
            if Stamp::of(&file).map_err(told)? != before
                || Stamp::read(&real).map_err(told)? != before
                || !db.one(id).map_err(told)?.is_some_and(|s| s.same(&summary))
            {
                return Err(told(Fault::Changed));
            }
            return Ok(view);
        }
        Err(told(Fault::Malformed))
    }
}

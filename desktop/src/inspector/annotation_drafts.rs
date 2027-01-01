use std::collections::HashMap;

const MAX_SESSIONS: usize = 128;
const MAX_BYTES: usize = 256 * 1024;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(super) enum Field {
    Tags,
    Notes,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Finish {
    Stale,
    NewerDraft,
    Clean,
    FailedCurrent,
    FailedOlder,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Draft {
    pub(super) text: String,
    pub(super) revision: u64,
    in_flight: Option<u64>,
    failed: bool,
    failed_revision: Option<u64>,
    baseline: Option<String>,
    undo: Option<String>,
}

#[derive(Default)]
pub(super) struct AnnotationDrafts {
    values: HashMap<(u64, String, Option<proxy::RecordInstance>), [Option<Draft>; 2]>,
    bytes: usize,
    revision: u64,
}

impl AnnotationDrafts {
    pub(super) fn field_index(field: Field) -> usize {
        match field {
            Field::Tags => 0,
            Field::Notes => 1,
        }
    }

    pub(super) fn get(
        &self,
        dataset: u64,
        id: &str,
        instance: Option<proxy::RecordInstance>,
        field: Field,
    ) -> Option<&Draft> {
        self.values
            .get(&(dataset, id.to_owned(), instance))?
            .get(Self::field_index(field))?
            .as_ref()
    }

    pub(super) fn is_in_flight(
        &self,
        dataset: u64,
        id: &str,
        instance: Option<proxy::RecordInstance>,
        field: Field,
    ) -> bool {
        self.get(dataset, id, instance, field)
            .is_some_and(|draft| draft.in_flight.is_some())
    }

    /// Reconcile live editor values and navigation stashing through the same bounded store.
    pub(super) fn sync_editor_value(
        &mut self,
        dataset: u64,
        id: &str,
        instance: Option<proxy::RecordInstance>,
        field: Field,
        text: String,
        saved: String,
    ) -> Result<(), ()> {
        let current = self.get(dataset, id, instance, field);
        let in_flight = current.is_some_and(|draft| draft.in_flight.is_some());
        let unconfirmed_reversion = current.is_some_and(|draft| {
            draft.failed
                && draft.failed_revision != Some(draft.revision)
                && draft.baseline.as_deref() == Some(text.as_str())
        });
        if text == saved && !in_flight && !unconfirmed_reversion {
            self.discard_field(dataset, id, instance, field);
            return Ok(());
        }
        self.edit_with_previous(dataset, id, instance, field, text, Some(saved))?;
        Ok(())
    }

    pub(super) fn edit(
        &mut self,
        dataset: u64,
        id: &str,
        instance: Option<proxy::RecordInstance>,
        field: Field,
        text: String,
    ) -> Result<u64, ()> {
        self.edit_with_previous(dataset, id, instance, field, text, None)
    }

    pub(super) fn edit_with_previous(
        &mut self,
        dataset: u64,
        id: &str,
        instance: Option<proxy::RecordInstance>,
        field: Field,
        text: String,
        previous: Option<String>,
    ) -> Result<u64, ()> {
        let key = (dataset, id.to_owned(), instance);
        let index = Self::field_index(field);
        let old = self
            .values
            .get(&key)
            .and_then(|fields| fields[index].as_ref());
        let old_len = old.map_or(0, |draft| draft.text.len());
        if let Some(existing) = old
            && existing.text == text
        {
            return Ok(existing.revision);
        }
        let old_text = old.map(|draft| draft.text.clone());
        let older_failure = old.is_some_and(|draft| draft.failed);
        let failed_revision = old.and_then(|draft| draft.failed_revision);
        let baseline = old
            .and_then(|draft| draft.baseline.clone())
            .or(previous.clone());
        let next_bytes = self
            .bytes
            .saturating_sub(old_len)
            .saturating_add(text.len());
        let new_session = !self.values.contains_key(&key);
        if (new_session && self.values.len() >= MAX_SESSIONS) || next_bytes > MAX_BYTES {
            return Err(());
        }
        self.revision = self.revision.wrapping_add(1).max(1);
        let revision = self.revision;
        let fields = self.values.entry(key).or_default();
        let in_flight = fields[index].as_ref().and_then(|draft| draft.in_flight);
        fields[index] = Some(Draft {
            text,
            revision,
            in_flight,
            failed: older_failure,
            failed_revision,
            baseline,
            undo: old_text.or(previous),
        });
        self.bytes = next_bytes;
        Ok(revision)
    }

    pub(super) fn begin_save(
        &mut self,
        dataset: u64,
        id: &str,
        instance: Option<proxy::RecordInstance>,
        field: Field,
    ) -> Option<u64> {
        let draft = self.values.get_mut(&(dataset, id.to_owned(), instance))?
            [Self::field_index(field)]
        .as_mut()?;
        if draft.in_flight.is_some() {
            return None;
        }
        draft.in_flight = Some(draft.revision);
        draft.failed = false;
        Some(draft.revision)
    }

    pub(super) fn saved(
        &mut self,
        dataset: u64,
        id: &str,
        instance: Option<proxy::RecordInstance>,
        field: Field,
        revision: u64,
    ) -> Finish {
        self.finish(dataset, id, instance, field, revision, true)
    }

    pub(super) fn failed(
        &mut self,
        dataset: u64,
        id: &str,
        instance: Option<proxy::RecordInstance>,
        field: Field,
        revision: u64,
    ) -> Finish {
        self.finish(dataset, id, instance, field, revision, false)
    }

    fn finish(
        &mut self,
        dataset: u64,
        id: &str,
        instance: Option<proxy::RecordInstance>,
        field: Field,
        revision: u64,
        success: bool,
    ) -> Finish {
        let key = (dataset, id.to_owned(), instance);
        let index = Self::field_index(field);
        let Some(fields) = self.values.get_mut(&key) else {
            return Finish::Stale;
        };
        let Some(draft) = fields[index].as_mut() else {
            return Finish::Stale;
        };
        if draft.in_flight != Some(revision) {
            return Finish::Stale;
        }
        if !success {
            draft.in_flight = None;
            draft.failed = true;
            draft.failed_revision = Some(revision);
            return if draft.revision == revision {
                Finish::FailedCurrent
            } else {
                Finish::FailedOlder
            };
        }
        if draft.revision != revision {
            draft.in_flight = None;
            draft.failed = false;
            return Finish::NewerDraft;
        }
        if let Some(draft) = fields[index].take() {
            self.bytes = self.bytes.saturating_sub(draft.text.len());
        }
        if fields.iter().all(Option::is_none) {
            self.values.remove(&key);
        }
        Finish::Clean
    }

    pub(super) fn cancel(
        &mut self,
        dataset: u64,
        id: &str,
        instance: Option<proxy::RecordInstance>,
        field: Field,
    ) -> bool {
        if self.is_in_flight(dataset, id, instance, field) {
            return false;
        }
        self.discard_field(dataset, id, instance, field);
        true
    }

    pub(super) fn status(
        &self,
        dataset: u64,
        id: &str,
        instance: Option<proxy::RecordInstance>,
        field: Field,
    ) -> Option<(&'static str, &'static str)> {
        let draft = self.get(dataset, id, instance, field)?;
        if draft.in_flight.is_some() {
            Some(("Saving…", "正在保存…"))
        } else if draft.failed && draft.failed_revision == Some(draft.revision) {
            Some((
                "This value failed to save; retry.",
                "此值保存失败；可重试。",
            ))
        } else if draft.failed && draft.baseline.as_deref() == Some(draft.text.as_str()) {
            Some((
                "Earlier save failed; current value is unconfirmed.",
                "较早的保存失败；当前值尚未确认。",
            ))
        } else if draft.failed {
            Some((
                "Earlier save failed; newer draft is unsaved. Retry to save it.",
                "较早的保存失败；新草稿未保存，可重试保存。",
            ))
        } else {
            Some(("Unsaved changes", "有未保存的更改"))
        }
    }

    pub(super) fn undo(
        &mut self,
        dataset: u64,
        id: &str,
        instance: Option<proxy::RecordInstance>,
        field: Field,
    ) -> bool {
        let key = (dataset, id.to_owned(), instance);
        let index = Self::field_index(field);
        let Some(draft) = self
            .values
            .get_mut(&key)
            .and_then(|fields| fields[index].as_mut())
        else {
            return false;
        };
        let Some(previous) = draft.undo.take() else {
            return false;
        };
        if draft.in_flight.is_none() && draft.baseline.as_deref() == Some(previous.as_str()) {
            if let Some(fields) = self.values.get_mut(&key) {
                if let Some(removed) = fields[index].take() {
                    self.bytes = self.bytes.saturating_sub(removed.text.len());
                }
                if fields.iter().all(Option::is_none) {
                    self.values.remove(&key);
                }
            }
            return true;
        }
        let next_bytes = self
            .bytes
            .saturating_sub(draft.text.len())
            .saturating_add(previous.len());
        if next_bytes > MAX_BYTES {
            return false;
        }
        self.bytes = next_bytes;
        draft.text = previous;
        self.revision = self.revision.wrapping_add(1).max(1);
        draft.revision = self.revision;
        draft.failed = false;
        draft.failed_revision = None;
        true
    }

    pub(super) fn discard_field(
        &mut self,
        dataset: u64,
        id: &str,
        instance: Option<proxy::RecordInstance>,
        field: Field,
    ) {
        let key = (dataset, id.to_owned(), instance);
        let index = Self::field_index(field);
        if let Some(fields) = self.values.get_mut(&key) {
            if let Some(draft) = fields[index].take() {
                self.bytes = self.bytes.saturating_sub(draft.text.len());
            }
            if fields.iter().all(Option::is_none) {
                self.values.remove(&key);
            }
        }
    }

    pub(super) fn retain_dataset(&mut self, dataset: u64) {
        let removed_bytes = self
            .values
            .iter()
            .filter(|((generation, _, _), _)| *generation != dataset)
            .flat_map(|(_, fields)| fields.iter().flatten())
            .map(|draft| draft.text.len())
            .sum::<usize>();
        self.values
            .retain(|(generation, _, _), _| *generation == dataset);
        self.bytes = self.bytes.saturating_sub(removed_bytes);
    }
}

#[cfg(test)]
#[derive(Clone, Default)]
pub(super) struct ReceiptPause {
    entered: std::sync::Arc<std::sync::atomic::AtomicBool>,
    release: std::sync::Arc<tokio::sync::Notify>,
}

#[cfg(test)]
impl ReceiptPause {
    pub(super) fn reached(&self) -> bool {
        self.entered.load(std::sync::atomic::Ordering::SeqCst)
    }
    pub(super) async fn wait(&self) {
        self.entered
            .store(true, std::sync::atomic::Ordering::SeqCst);
        self.release.notified().await;
    }
    pub(super) fn release(&self) {
        self.release.notify_one();
    }
}

#[cfg(test)]
mod tests {
    use super::{AnnotationDrafts, Field, Finish};

    #[test]
    fn same_id_fields_restore_empty_and_isolate_generations() {
        let mut drafts = AnnotationDrafts::default();
        drafts
            .edit(7, "same", None, Field::Tags, String::new())
            .unwrap();
        drafts
            .edit(7, "same", None, Field::Notes, "long note".into())
            .unwrap();
        assert_eq!(drafts.get(7, "same", None, Field::Tags).unwrap().text, "");
        assert_eq!(
            drafts.get(7, "same", None, Field::Notes).unwrap().text,
            "long note"
        );
        assert!(drafts.get(8, "same", None, Field::Tags).is_none());
        drafts.retain_dataset(8);
        assert!(drafts.get(7, "same", None, Field::Notes).is_none());
    }

    #[test]
    fn delayed_save_does_not_clear_newer_revision_and_failure_keeps_draft() {
        let mut drafts = AnnotationDrafts::default();
        let submitted = drafts
            .edit(1, "A", None, Field::Notes, "first".into())
            .unwrap();
        assert_eq!(
            drafts.begin_save(1, "A", None, Field::Notes),
            Some(submitted)
        );
        let newer = drafts
            .edit(1, "A", None, Field::Notes, "second".into())
            .unwrap();
        assert_eq!(drafts.begin_save(1, "A", None, Field::Notes), None);
        assert_eq!(
            drafts.saved(1, "A", None, Field::Notes, submitted),
            Finish::NewerDraft
        );
        assert_eq!(
            drafts.get(1, "A", None, Field::Notes).unwrap().text,
            "second"
        );
        assert_eq!(drafts.begin_save(1, "A", None, Field::Notes), Some(newer));
        assert_eq!(
            drafts.saved(1, "A", None, Field::Notes, newer),
            Finish::Clean
        );
        assert!(drafts.get(1, "A", None, Field::Notes).is_none());
        let failed = drafts
            .edit(1, "A", None, Field::Notes, "retry me".into())
            .unwrap();
        assert_eq!(drafts.begin_save(1, "A", None, Field::Notes), Some(failed));
        drafts.failed(1, "A", None, Field::Notes, failed);
        assert_eq!(
            drafts.status(1, "A", None, Field::Notes),
            Some((
                "This value failed to save; retry.",
                "此值保存失败；可重试。"
            ))
        );
        assert_eq!(drafts.begin_save(1, "A", None, Field::Notes), Some(failed));
        assert_eq!(
            drafts.get(1, "A", None, Field::Notes).unwrap().text,
            "retry me"
        );
    }

    #[test]
    fn a_b_a_and_same_host_ids_keep_separate_fields() {
        let mut drafts = AnnotationDrafts::default();
        drafts
            .edit(3, "host-A-id", None, Field::Tags, "A tags".into())
            .unwrap();
        drafts
            .edit(3, "host-B-id", None, Field::Tags, "B tags".into())
            .unwrap();
        drafts
            .edit(3, "host-A-id", None, Field::Notes, "A note".into())
            .unwrap();
        assert_eq!(
            drafts.get(3, "host-A-id", None, Field::Tags).unwrap().text,
            "A tags"
        );
        assert_eq!(
            drafts.get(3, "host-B-id", None, Field::Tags).unwrap().text,
            "B tags"
        );
        assert_eq!(
            drafts.get(3, "host-A-id", None, Field::Notes).unwrap().text,
            "A note"
        );
    }

    #[test]
    fn cancel_does_not_claim_to_retract_an_in_flight_write() {
        let mut drafts = AnnotationDrafts::default();
        let revision = drafts
            .edit(4, "A", None, Field::Tags, "submitted".into())
            .unwrap();
        drafts.begin_save(4, "A", None, Field::Tags);
        assert!(!drafts.cancel(4, "A", None, Field::Tags));
        assert_eq!(
            drafts.get(4, "A", None, Field::Tags).unwrap().revision,
            revision
        );
        drafts.saved(4, "A", None, Field::Tags, revision);
        assert!(drafts.get(4, "A", None, Field::Tags).is_none());
    }

    #[test]
    fn stale_generation_result_cannot_clear_same_id_new_generation_draft() {
        let mut drafts = AnnotationDrafts::default();
        let old = drafts
            .edit(10, "same-id", None, Field::Notes, "old".into())
            .unwrap();
        let current = drafts
            .edit(11, "same-id", None, Field::Notes, "new generation".into())
            .unwrap();
        drafts.begin_save(10, "same-id", None, Field::Notes);
        drafts.begin_save(11, "same-id", None, Field::Notes);
        assert_eq!(
            drafts.saved(10, "same-id", None, Field::Notes, old),
            Finish::Clean
        );
        assert_eq!(
            drafts.get(11, "same-id", None, Field::Notes).unwrap().text,
            "new generation"
        );
        assert_eq!(
            drafts.saved(11, "same-id", None, Field::Notes, current),
            Finish::Clean
        );
    }

    #[test]
    fn capacity_rejects_without_evicting_dirty_content() {
        let mut drafts = AnnotationDrafts::default();
        drafts
            .edit(1, "A", None, Field::Notes, "kept".into())
            .unwrap();
        assert!(
            drafts
                .edit(1, "A", None, Field::Tags, "x".repeat(256 * 1024))
                .is_err()
        );
        assert_eq!(drafts.get(1, "A", None, Field::Notes).unwrap().text, "kept");
    }

    #[test]
    fn same_id_replacement_instances_isolate_success_failure_and_fields() {
        let mut drafts = AnnotationDrafts::default();
        let a = Some(proxy::TrafficStorage::new_record_instance().expect("A instance"));
        let b = Some(proxy::TrafficStorage::new_record_instance().expect("B instance"));
        let a_note = drafts
            .edit(8, "same", a, Field::Notes, "A note".into())
            .unwrap();
        let b_note = drafts
            .edit(8, "same", b, Field::Notes, "B note".into())
            .unwrap();
        let a_tag = drafts
            .edit(8, "same", a, Field::Tags, "A tag".into())
            .unwrap();
        let b_tags = drafts
            .edit(8, "same", b, Field::Tags, "B tag".into())
            .unwrap();
        assert_eq!(drafts.begin_save(8, "same", a, Field::Notes), Some(a_note));
        assert_eq!(drafts.begin_save(8, "same", a, Field::Tags), Some(a_tag));
        assert_eq!(drafts.begin_save(8, "same", b, Field::Notes), Some(b_note));
        assert_eq!(drafts.begin_save(8, "same", b, Field::Tags), Some(b_tags));
        assert_eq!(
            drafts.saved(8, "same", a, Field::Notes, a_note),
            Finish::Clean
        );
        assert!(drafts.is_in_flight(8, "same", b, Field::Notes));
        assert!(drafts.is_in_flight(8, "same", b, Field::Tags));
        assert_eq!(
            drafts.get(8, "same", b, Field::Notes).unwrap().text,
            "B note"
        );
        assert_eq!(
            drafts.failed(8, "same", a, Field::Tags, a_tag),
            Finish::FailedCurrent
        );
        assert!(drafts.is_in_flight(8, "same", b, Field::Tags));
        assert_eq!(
            drafts.failed(8, "same", b, Field::Notes, b_note),
            Finish::FailedCurrent
        );
        assert!(drafts.is_in_flight(8, "same", b, Field::Tags));
        assert_eq!(
            drafts.get(8, "same", b, Field::Notes).unwrap().text,
            "B note"
        );
        assert_eq!(drafts.begin_save(8, "same", b, Field::Notes), Some(b_note));
        assert_eq!(
            drafts.saved(8, "same", b, Field::Notes, b_note),
            Finish::Clean
        );
        assert_eq!(
            drafts.saved(8, "same", b, Field::Tags, b_tags),
            Finish::Clean
        );
    }

    #[test]
    fn newer_edit_and_undo_to_baseline_remain_intent_aware_while_saving() {
        let mut drafts = AnnotationDrafts::default();
        drafts
            .sync_editor_value(2, "A", None, Field::Notes, "v1".into(), "v0".into())
            .unwrap();
        let v1 = drafts.begin_save(2, "A", None, Field::Notes).unwrap();
        drafts
            .sync_editor_value(2, "A", None, Field::Notes, "v2".into(), "v0".into())
            .unwrap();
        let v2 = drafts.get(2, "A", None, Field::Notes).unwrap().revision;
        assert_ne!(v1, v2);
        assert_eq!(
            drafts.saved(2, "A", None, Field::Notes, v1),
            Finish::NewerDraft
        );
        assert_eq!(drafts.get(2, "A", None, Field::Notes).unwrap().text, "v2");
        assert_eq!(drafts.failed(2, "A", None, Field::Notes, v1), Finish::Stale);
    }

    #[test]
    fn explicit_undo_to_confirmed_value_removes_only_that_field() {
        let mut drafts = AnnotationDrafts::default();
        drafts
            .edit_with_previous(
                3,
                "A",
                None,
                Field::Notes,
                "changed".into(),
                Some("stored".into()),
            )
            .unwrap();
        drafts
            .edit(3, "A", None, Field::Tags, "tag draft".into())
            .unwrap();
        assert!(drafts.undo(3, "A", None, Field::Notes));
        assert!(drafts.get(3, "A", None, Field::Notes).is_none());
        assert_eq!(
            drafts.get(3, "A", None, Field::Tags).unwrap().text,
            "tag draft"
        );
        assert!(drafts.cancel(3, "A", None, Field::Tags));
        assert!(drafts.get(3, "A", None, Field::Tags).is_none());
    }
}

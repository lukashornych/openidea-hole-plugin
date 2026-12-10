/** The Send to Agent dialog: the references, the sandbox they go to, a note, Send (the IDE draws Close; Escape cancels). */
import { useEffect, useRef, useState } from "preact/hooks";
import { NOTE_MAX_UTF16 } from "../protocol";
import { type NoteDialogState, noteDialogState, referencesText } from "../session/note";
import type { DialogProps } from "./page";

export function SendNoteDialog({ client, close }: DialogProps) {
  const [state, setState] = useState<NoteDialogState | null>();
  const [target, setTarget] = useState("");
  const [note, setNote] = useState("");
  const [busy, setBusy] = useState(false);
  // one send per dialog: set until a send fails, so a held or repeated shortcut cannot send twice
  const sending = useRef(false);
  const textArea = useRef<HTMLTextAreaElement>(null);
  useEffect(() => {
    void client.dialogState("send-note").then(
      (value) => {
        const read = noteDialogState(value) ?? null;
        setState(read);
        if (read) setTarget(read.selected);
      },
      () => setState(null),
    );
  }, [client]);
  // the web view may ignore `autofocus` on an element drawn after the page loaded
  useEffect(() => textArea.current?.focus(), [state]);

  const chosen = state ? (state.targets.find((t) => t.instanceId === target) ?? state.targets[0]) : undefined;
  const send = async () => {
    if (!state || !chosen || sending.current) return;
    sending.current = true;
    setBusy(true);
    const sent = await client.sendNote(state.origin, chosen.instanceId, state.references, note);
    if (sent) {
      close();
      return;
    }
    sending.current = false;
    setBusy(false);
  };
  const latest = useRef(send);
  latest.current = send;
  // on the document: the shortcut works wherever the focus is in the page
  useEffect(() => {
    const keydown = (e: KeyboardEvent) => {
      if (e.key !== "Enter" || !(e.ctrlKey || e.metaKey)) return;
      e.preventDefault();
      if (!e.repeat) void latest.current();
    };
    document.addEventListener("keydown", keydown);
    return () => document.removeEventListener("keydown", keydown);
  }, []);

  if (state === undefined) return <div class="dialog-page" />;
  if (state === null) {
    return (
      <div class="dialog-page">
        <p class="error">What to send is no longer available; pick the action again.</p>
      </div>
    );
  }

  const references = referencesText(state.references, chosen?.projectDirectory);
  const lines = state.references.every((r) => r.firstLine !== undefined);
  return (
    <div class="dialog-page">
      <div class="form note-form">
        {state.references.length === 1 ? (
          <label>
            Reference
            <input readOnly value={references} />
          </label>
        ) : (
          <label>
            References
            <textarea readOnly wrap="off" rows={Math.min(state.references.length, 4)} value={references} />
          </label>
        )}
        {chosen ? (
          <label>
            Sandbox
            <select value={chosen.instanceId} onChange={(e) => setTarget(e.currentTarget.value)}>
              {state.targets.map((t) => (
                <option key={t.instanceId} value={t.instanceId}>
                  {t.label}
                </option>
              ))}
            </select>
          </label>
        ) : (
          <p class="error">No agent is running in the Hole tool window. Start one to send a note.</p>
        )}
        <label class="note">
          Note
          <textarea
            ref={textArea}
            autoFocus
            disabled={!chosen}
            maxLength={NOTE_MAX_UTF16}
            value={note}
            placeholder={`Optional: what the agent should do with ${lines ? "these lines" : "these files"}`}
            onInput={(e) => setNote(e.currentTarget.value)}
          />
        </label>
      </div>
      <div class="buttons">
        <span class="dim">{navigator.platform.startsWith("Mac") ? "⌘↵" : "Ctrl+Enter"} sends</span>
        <span class="spacer" />
        <button type="button" class="primary" disabled={busy || !chosen} onClick={() => void send()}>
          Send
        </button>
      </div>
    </div>
  );
}

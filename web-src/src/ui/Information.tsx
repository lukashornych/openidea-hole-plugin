/** The Information box of a tab: its instance ID to copy. */
import { useState } from "preact/hooks";
import { QuestionBox } from "./QuestionBox";

export function Information(props: { instanceId: string; copy(text: string): Promise<boolean>; onClose(): void }) {
  const [status, setStatus] = useState("");
  return (
    <QuestionBox>
      <p class="dialog-title">Sandbox Information</p>
      <p>
        Instance ID:{" "}
        <input class="instance-id" readOnly value={props.instanceId} onFocus={(e) => e.currentTarget.select()} />
      </p>
      {status && <p class="hint">{status}</p>}
      <div class="buttons">
        <button
          type="button"
          onClick={async () => setStatus((await props.copy(props.instanceId)) ? "Copied." : "Copying is not permitted.")}
        >
          Copy
        </button>
        <button type="button" class="primary" autoFocus onClick={props.onClose}>
          Close
        </button>
      </div>
    </QuestionBox>
  );
}

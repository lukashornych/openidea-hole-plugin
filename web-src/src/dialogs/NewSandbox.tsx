/** The New Sandbox dialog: the form with default values, Save as Favourite…, Cancel, Start in Debug Shell, Start. */
import { useEffect, useState } from "preact/hooks";
import { validate } from "../favourites/form";
import { favouriteOf } from "../favourites/model";
import { type SandboxConfig, type StartMode, defaultConfig } from "../protocol";
import { Overlay } from "../ui/Overlay";
import { SandboxForm, useFormFacts } from "../ui/SandboxForm";
import type { DialogProps } from "./page";

export function NewSandbox({ client, close }: DialogProps) {
  const [config, setConfig] = useState<SandboxConfig>(defaultConfig());
  const facts = useFormFacts(client, config);
  const [asking, setAsking] = useState(false);
  const [busy, setBusy] = useState(false);
  const [origin, setOrigin] = useState<string>();
  const problems = validate(config, facts.checks);
  useEffect(() => {
    void client.dialogState("new-sandbox").then((state) => client.origin(state)).then(setOrigin, () => {});
  }, [client]);

  const start = async (mode: StartMode) => {
    // one start per click: the dialog closes only after the round trip
    if (problems.length || busy) return;
    setBusy(true);
    const started = await client.startSandbox(config, mode, origin);
    setBusy(false);
    if (started) close();
  };

  const saveAsFavourite = (storePath: boolean) => {
    setAsking(false);
    const name = `${config.agent.trim() || "agent"}${config.profile.trim() ? `:${config.profile.trim()}` : ""}`;
    void client.openDialog("edit-favourites", { prefill: favouriteOf(name, "project", config, storePath), origin });
  };

  return (
    <div class="dialog-page">
      <div class="scroll">
        <SandboxForm
          client={client}
          config={config}
          onChange={setConfig}
          checks={facts.checks}
          preview={facts.preview}
          problems={problems}
          onRecheck={facts.recheck}
        />
      </div>
      <div class="buttons">
        <button type="button" onClick={() => setAsking(true)} disabled={problems.length > 0}>
          Save as Favourite…
        </button>
        <span class="spacer" />
        <button type="button" onClick={close}>
          Cancel
        </button>
        <button type="button" disabled={busy || problems.length > 0} onClick={() => void start("debug")}>
          Start in Debug Shell
        </button>
        <button type="button" class="primary" disabled={busy || problems.length > 0} onClick={() => void start("agent")}>
          Start
        </button>
      </div>
      {asking && (
        <Overlay onEscape={() => setAsking(false)}>
            <p class="dialog-title">Save as Favourite</p>
            <p>
              Store the project path '{config.projectPath.trim() || "."}' in the favourite? It will always start there.
              Otherwise the location is chosen at every start.
            </p>
            <div class="buttons">
              <button type="button" onClick={() => setAsking(false)}>
                Cancel
              </button>
              <button type="button" onClick={() => saveAsFavourite(false)}>
                Choose at Start
              </button>
              <button type="button" class="primary" autoFocus onClick={() => saveAsFavourite(true)}>
                Store Path
              </button>
            </div>
        </Overlay>
      )}
    </div>
  );
}


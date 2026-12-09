/**
 * The Edit Favourites dialog: the favourites on the left (This project / All projects), the selected one's
 * name, storage and form on the right. OK stores all of them.
 */
import { useEffect, useState } from "preact/hooks";
import { type Problem, validate } from "../favourites/form";
import { type Favourite, type FavouriteScope, type Favourites, fromStored } from "../favourites/model";
import { type SandboxConfig, agentSpec, defaultConfig } from "../protocol";
import { Icon } from "../ui/icons";
import { SandboxForm, useFormFacts } from "../ui/SandboxForm";
import type { DialogProps } from "./page";

/** A favourite in the dialog: the form edits its config with the project path put in. */
interface Row {
  key: number;
  name: string;
  scope: FavouriteScope;
  /** The favourite's config with `projectPath` holding its stored path ("" = choose at start). */
  config: SandboxConfig;
}

let nextKey = 1;

function row(favourite: Favourite): Row {
  return { key: nextKey++, name: favourite.name, scope: favourite.scope, config: { ...favourite.config, projectPath: favourite.projectPath } };
}

function favouriteOfRow(r: Row): Favourite {
  return { name: r.name.trim(), scope: r.scope, config: { ...r.config, projectPath: "." }, projectPath: r.config.projectPath.trim() };
}

/** The prefill a dialog was opened with (Save as Favourite…), undefined when none. */
export function prefillOf(state: unknown): Favourite | undefined {
  if (typeof state !== "object" || state === null || !("prefill" in state)) return undefined;
  const prefill = (state as { prefill: unknown }).prefill;
  const scope = (prefill as { scope?: unknown })?.scope === "global" ? "global" : "project";
  return fromStored([prefill], scope)[0];
}

export function EditFavourites({ client, close }: DialogProps) {
  const [rows, setRows] = useState<Row[]>();
  const [selected, setSelected] = useState<number>();
  const [error, setError] = useState("");

  useEffect(() => {
    void (async () => {
      const [favourites, state] = await Promise.all([client.favourites(), client.dialogState("edit-favourites")]);
      const loaded = [...favourites.project, ...favourites.global].map(row);
      const prefill = prefillOf(state);
      if (prefill) loaded.push(row(prefill));
      setRows(loaded);
      setSelected(prefill ? loaded[loaded.length - 1].key : loaded[0]?.key);
    })().catch((e) => console.error(e));
  }, [client]);

  const current = rows?.find((r) => r.key === selected);
  const facts = useFormFacts(client, current ? { ...current.config, projectPath: current.config.projectPath || "." } : defaultConfig());
  const update = (patch: Partial<Row>) => setRows(rows?.map((r) => (r.key === selected ? { ...r, ...patch } : r)));
  const problemsOf = (r: Row): Problem[] => [
    ...(r.name.trim() ? [] : [{ field: "name" as const, index: -1, message: "Enter a name." }]),
    ...validate(r.config, r === current ? facts.checks : undefined, true),
  ];
  const problems = current ? problemsOf(current) : [];
  const invalid = rows?.some((r) => problemsOf(r).length > 0) ?? true;

  const add = (base?: Row) => {
    const created: Row = base
      ? { ...base, key: nextKey++, name: `${base.name} (copy)` }
      : { key: nextKey++, name: "New favourite", scope: "project", config: { ...defaultConfig(), projectPath: "" } };
    setRows([...(rows ?? []), created]);
    setSelected(created.key);
  };

  const remove = () => {
    if (!rows || !current) return;
    const index = rows.indexOf(current);
    const rest = rows.filter((r) => r !== current);
    setRows(rest);
    setSelected(rest[Math.min(index, rest.length - 1)]?.key);
  };

  const save = async () => {
    if (!rows || invalid) return;
    const favourites: Favourites = {
      project: rows.filter((r) => r.scope === "project").map(favouriteOfRow),
      global: rows.filter((r) => r.scope === "global").map(favouriteOfRow),
    };
    if (await client.saveFavourites(favourites)) close();
    else setError("The favourites could not be saved.");
  };

  if (!rows) return <div class="dialog-page" />;

  return (
    <div class="dialog-page">
      <div class="master-detail">
        <div class="master">
          <div class="toolbar" role="toolbar">
            <button type="button" class="k-ib" title="Add" aria-label="Add" onClick={() => add()}>
              <Icon name="add" />
            </button>
            <button type="button" class="k-ib" title="Remove" aria-label="Remove" disabled={!current} onClick={remove}>
              <Icon name="remove" />
            </button>
            <button
              type="button"
              class="k-ib"
              title="Copy"
              aria-label="Copy"
              disabled={!current}
              onClick={() => current && add(current)}
            >
              <Icon name="copy" />
            </button>
          </div>
          {(["project", "global"] as const).map((scope) => {
            const group = rows.filter((r) => r.scope === scope);
            if (!group.length) return null;
            return (
              <div key={scope}>
                <p class="group">{scope === "project" ? "This project" : "All projects"}</p>
                {group.map((r) => (
                  <button
                    key={r.key}
                    type="button"
                    class={`list-row${r.key === selected ? " selected" : ""}${problemsOf(r).length ? " invalid" : ""}`}
                    title={agentSpec(r.config)}
                    onClick={() => setSelected(r.key)}
                  >
                    {r.name || "(no name)"}
                  </button>
                ))}
              </div>
            );
          })}
        </div>
        <div class="detail scroll">
          {current ? (
            <>
              <label>
                Name
                <input value={current.name} onInput={(e) => update({ name: e.currentTarget.value })} />
              </label>
              {problems.find((p) => p.field === "name") && <p class="error">Enter a name.</p>}
              <label>
                Stored in
                <select value={current.scope} onChange={(e) => update({ scope: e.currentTarget.value as FavouriteScope })}>
                  <option value="project">This project</option>
                  <option value="global">All projects</option>
                </select>
              </label>
              <SandboxForm
                client={client}
                config={current.config}
                onChange={(config) => update({ config })}
                checks={facts.checks}
                preview={facts.preview}
                problems={problems}
                projectPathOptional
                onRecheck={facts.recheck}
              />
            </>
          ) : (
            <p class="dim">No favourites. Add one with +.</p>
          )}
        </div>
      </div>
      {error && <p class="error">{error}</p>}
      <div class="buttons">
        <span class="spacer" />
        <button type="button" class="primary" disabled={invalid} onClick={() => void save()}>
          OK
        </button>
      </div>
    </div>
  );
}

/** Mounts a dialog page: its channel to the code, the IDE's theme, and closing the dialog. */
import { type ComponentType, render } from "preact";
import { Channel, type IdeBridge } from "../host/channel";
import { PluginClient } from "../host/client";
import "../ui/kit.css";
import "../main.css";
import "./dialogs.css";

export interface DialogProps {
  client: PluginClient;
  /** Closes the dialog (Escape and the title bar close it too). */
  close(): void;
}

export function mountDialog(Page: ComponentType<DialogProps>): void {
  const ide = window.openidea;
  // outside the IDE (a browser during development) nothing answers
  const bridge: IdeBridge = ide ?? { postMessage() {}, onMessage() {} };
  const client = new PluginClient(new Channel(bridge));
  const close = () => void ide?.dialog?.close();
  render(<Page client={client} close={close} />, document.getElementById("app")!);
}

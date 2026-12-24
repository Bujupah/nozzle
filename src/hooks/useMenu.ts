import { listen } from "@tauri-apps/api/event";
import { useEffect, useRef } from "react";
import { isDesktop } from "@/lib/backend";
import { invoke } from "@tauri-apps/api/core";

export type MenuState = {
  recent: Array<{ id: string; title: string }>;
  has_part: boolean;
  busy: boolean;
  assembled: boolean;
  overhang: boolean;
  section: boolean;
  measure: boolean;
  point: boolean;
  compare: boolean;
};

/** Runs a menu command once, even when Windows delivers it twice. */
export function useMenu(state: MenuState, onCommand: (id: string) => void) {
  const latest = useRef(onCommand);
  latest.current = onCommand;
  const last = useRef({ id: "", at: 0 });

  useEffect(() => {
    if (!isDesktop) return;
    void invoke("set_menu_state", { state }).catch(() => undefined);
  }, [state]);

  useEffect(() => {
    if (!isDesktop) return;
    let stop: (() => void) | undefined;
    void listen<string>("menu", (event) => {
      const now = Date.now();
      if (event.payload === last.current.id && now - last.current.at < 400) return;
      last.current = { id: event.payload, at: now };
      latest.current(event.payload);
    }).then((unlisten) => {
      stop = unlisten;
    });
    return () => stop?.();
  }, []);
}

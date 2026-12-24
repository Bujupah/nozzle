import type { Session, Turn, Version } from "@/lib/types";

const DB = "nozzle";
const STORE = "sessions";

function open(): Promise<IDBDatabase> {
  return new Promise((resolve, reject) => {
    const request = indexedDB.open(DB, 1);
    request.onupgradeneeded = () => request.result.createObjectStore(STORE, { keyPath: "id" });
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error);
  });
}

async function withStore<T>(
  mode: IDBTransactionMode,
  work: (store: IDBObjectStore) => IDBRequest<T>,
): Promise<T> {
  const db = await open();
  try {
    return await new Promise<T>((resolve, reject) => {
      const request = work(db.transaction(STORE, mode).objectStore(STORE));
      request.onsuccess = () => resolve(request.result);
      request.onerror = () => reject(request.error);
    });
  } finally {
    db.close();
  }
}

/** Sessions saved by an earlier release lack what was added since. */
function upgraded(session: Session): Session {
  const version = (v: Version): Version => ({
    ...v,
    colors: v.colors ?? [],
    assembly: v.assembly ?? null,
    mesh: { ...v.mesh, colors: v.mesh.colors ?? [] },
  });
  const turn = (t: Turn): Turn => ({
    ...t,
    pictures: t.pictures ?? [],
    models: t.models ?? [],
    marks: t.marks ?? [],
    opened: t.opened ?? null,
  });
  return {
    ...session,
    versions: session.versions.map(version),
    turns: session.turns.map(turn),
  };
}

export async function listSessions(): Promise<Session[]> {
  const all = await withStore<Session[]>("readonly", (store) => store.getAll());
  return all.map(upgraded).sort((a, b) => b.updatedAt - a.updatedAt);
}

export async function saveSession(session: Session): Promise<void> {
  // A part that is still being written is only for the moment it is shown.
  const kept: Session = {
    ...session,
    turns: session.turns.map((turn) => ({
      ...turn,
      events: turn.events.filter((event) => event.type !== "part_grew"),
    })),
  };
  await withStore("readwrite", (store) => store.put(kept));
}

export async function deleteSession(id: string): Promise<void> {
  await withStore("readwrite", (store) => store.delete(id));
}

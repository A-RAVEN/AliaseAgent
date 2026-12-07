interface CoreRuntime {
  profile?: string;
  dataRoot?: string;
}

/** A core restart keeps its namespace. A legacy peer without an identity uses memory only. */
export function coreChatStorageScope(source: string, mode: string, identity?: CoreRuntime): string | undefined {
  const { profile, dataRoot } = identity ?? {};
  if (typeof profile !== 'string' || !profile || typeof dataRoot !== 'string' || !dataRoot) {
    return undefined;
  }
  return JSON.stringify([source, mode, profile, dataRoot]);
}

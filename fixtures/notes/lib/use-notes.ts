import useSWR, { mutate } from "swr";

export function useNotes(query: string, enabled: boolean) {
  const { data } = useSWR<string[]>(enabled && query && `/api/notes?${new URLSearchParams({ query }).toString()}`);
  return data ?? [];
}

export function refresh() {
  return mutate("/api/members");
}

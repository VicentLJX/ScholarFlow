import type { SelectionTask } from "./pdf/evidence";

export type TaskModels = Partial<Record<SelectionTask, string>>;
export type ProfileRef = { id: string };
export type TaskHub<P extends ProfileRef> = { profiles: P[]; defaultId: string | null; taskModels?: TaskModels };

/** The profile a task should use: its assigned model if still saved, otherwise the default. */
export function profileFor<P extends ProfileRef>(hub: TaskHub<P>, task?: SelectionTask): P | undefined {
  const assigned = task ? hub.taskModels?.[task] : undefined;
  const profile = assigned ? hub.profiles.find(profile => profile.id === assigned) : undefined;
  return profile ?? hub.profiles.find(profile => profile.id === hub.defaultId);
}

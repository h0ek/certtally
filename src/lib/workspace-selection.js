export const DEFAULT_WORKSPACE_ID = '00000000-0000-4000-8000-000000000001';

export function chooseWorkspaceId(workspaces, remembered) {
  if (typeof remembered === 'string' && workspaces.some((item) => item.id === remembered)) return remembered;
  return workspaces.some((item) => item.id === DEFAULT_WORKSPACE_ID) ? DEFAULT_WORKSPACE_ID : null;
}

import test from 'node:test';
import assert from 'node:assert/strict';
import { DEFAULT_WORKSPACE_ID, chooseWorkspaceId } from '../src/lib/workspace-selection.js';

const other = 'f7265fb5-aa9f-481d-9458-2c99aee1c8dc';
const entries = [{ id: other }, { id: DEFAULT_WORKSPACE_ID }];

test('restores a previously selected workspace', () => {
  assert.equal(chooseWorkspaceId(entries, other), other);
});

test('defaults only to the known Personal workspace', () => {
  assert.equal(chooseWorkspaceId(entries, null), DEFAULT_WORKSPACE_ID);
  assert.equal(chooseWorkspaceId(entries, '../outside'), DEFAULT_WORKSPACE_ID);
});

test('does not select an arbitrary workspace when the default is missing', () => {
  assert.equal(chooseWorkspaceId([{ id: other }], null), null);
  assert.equal(chooseWorkspaceId([], other), null);
});

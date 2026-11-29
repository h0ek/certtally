import assert from 'node:assert/strict';
import {test} from 'node:test';
import {scrollRegion} from '../src/lib/scroll-region.js';

test('keyboard focus follows actual overflow and releases the observer',()=>{
  let update, closed=false;
  globalThis.ResizeObserver = class {constructor(callback){update=callback;} observe(){} disconnect(){closed=true;}};
  const node={scrollWidth:90,clientWidth:100,scrollHeight:20,clientHeight:20,removeAttribute(){delete this.tabIndex;}};
  try {
    const action=scrollRegion(node);
    assert.equal(node.tabIndex,undefined);
    node.scrollWidth=101;update();assert.equal(node.tabIndex,0);
    node.clientWidth=150;update();assert.equal(node.tabIndex,undefined);
    action.destroy();assert.equal(closed,true);
  } finally { delete globalThis.ResizeObserver; }
});

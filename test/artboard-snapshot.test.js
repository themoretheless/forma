import { test } from 'node:test';
import assert from 'node:assert/strict';
import {
  artboardCanvas,
  artboardFrame,
  snapshotArtboard,
  snapshotSvg,
} from '../src/preview/artboard-snapshot.js';

function fakeDocument({ primary = null, any = null } = {}) {
  const created = [];
  return {
    created,
    querySelector: selector =>
      selector === '.preview-group-primary .ui-node'
        ? primary
        : selector === '#preview'
          ? null
          : any,
    querySelectorAll: () => [],
    createElement: tag => {
      const canvas = tag === 'canvas';
      const element = {
        tag,
        width: 0,
        height: 0,
        style: { cssText: '', setProperty() {} },
        setAttribute() {},
        append() {},
        getContext: () => ({
          fillStyle: '',
          fillRect() {},
          drawImage() {},
        }),
        toDataURL: () => 'data:image/png;base64,AAAA',
      };
      if (!canvas) delete element.toDataURL;
      created.push(element);
      return element;
    },
  };
}

function fakeFrame(width, height, children = []) {
  const make = source => ({
    style: { setProperty() {} },
    children: [],
    cloneNode: () => make(source),
    removeAttribute() {},
    getBoundingClientRect: () => ({ width: source.width, height: source.height }),
  });
  const frame = make({ width, height });
  frame.children = children;
  return frame;
}

function withBrowser(fn) {
  const original = {
    getComputedStyle: globalThis.getComputedStyle,
    XMLSerializer: globalThis.XMLSerializer,
    Image: globalThis.Image,
  };
  globalThis.getComputedStyle = () => ({
    getPropertyValue: () => '',
    backgroundColor: 'rgba(0, 0, 0, 0)',
  });
  globalThis.XMLSerializer = class {
    serializeToString() {
      return '<div xmlns="http://www.w3.org/1999/xhtml" />';
    }
  };
  globalThis.Image = class {
    set src(value) {
      this._src = value;
      queueMicrotask(() => this.onload?.());
    }
    get src() {
      return this._src;
    }
  };
  return Promise.resolve()
    .then(fn)
    .finally(() => {
      for (const [key, value] of Object.entries(original)) {
        if (value === undefined) delete globalThis[key];
        else globalThis[key] = value;
      }
    });
}

test('the snapshot document is sized to the artboard and rounds its edges', () => {
  const svg = snapshotSvg(439.6, 0.2, '<div id="x" />');
  assert.ok(svg.startsWith('<svg xmlns="http://www.w3.org/2000/svg" width="440" height="1">'));
  assert.ok(svg.includes('<foreignObject width="100%" height="100%">'));
  assert.ok(svg.endsWith('<div id="x" /></foreignObject></svg>'));
});

test('the primary pane is preferred and any artboard is the fallback', () => {
  const primary = { name: 'primary' };
  const any = { name: 'any' };
  assert.equal(artboardFrame(fakeDocument({ primary, any })), primary);
  assert.equal(artboardFrame(fakeDocument({ any })), any);
  assert.equal(artboardFrame(fakeDocument()), null);
});

test('a root container of any type is an artboard, not only Frame', () => {
  const column = { className: 'ui-node column' };
  const doc = { querySelector: selector => (selector === '.ui-node' ? column : null) };
  assert.equal(artboardFrame(doc), column);
});

test('snapshotting without a frame reports the missing preview', async () => {
  await assert.rejects(
    withBrowser(() => snapshotArtboard({ doc: fakeDocument() })),
    /Артборд не найден/,
  );
});

test('the scale multiplies pixels without changing the layout size', async () => {
  await withBrowser(async () => {
    const doc = fakeDocument();
    const frame = fakeFrame(1440, 900, []);
    const shot = await snapshotArtboard({ frame, scale: 2, doc });
    assert.equal(shot.width, 2880);
    assert.equal(shot.height, 1800);
    assert.equal(shot.scale, 2);
    assert.ok(shot.dataUrl.startsWith('data:image/png;base64,'));
    const canvas = doc.created.find(element => element.tag === 'canvas');
    assert.equal(canvas.width, 2880);
  });
});

test('an absurd scale stays inside the export limit', async () => {
  await withBrowser(async () => {
    const shot = await snapshotArtboard({
      frame: fakeFrame(10, 10),
      scale: 50,
      doc: fakeDocument(),
    });
    assert.equal(shot.scale, 4);
    assert.equal(shot.width, 40);
  });
});

function vectorDocument(canvases) {
  const host = { querySelectorAll: () => canvases };
  return {
    querySelector: selector => (selector === '#preview' ? host : null),
    createElement: tag => ({
      tag,
      width: 0,
      height: 0,
      style: { cssText: '', setProperty() {} },
      setAttribute() {},
      append() {},
      getContext: () => ({ fillStyle: '', fillRect() {}, drawImage() {} }),
      toDataURL: () => 'data:image/png;base64,AAAA',
    }),
  };
}

test('the vector artboard is the biggest legacy canvas', () => {
  const small = { width: 100, height: 24 };
  const scene = { width: 380, height: 240 };
  assert.equal(artboardCanvas(vectorDocument([small, scene])), scene);
  assert.equal(artboardCanvas(vectorDocument([small])), small);
  assert.equal(artboardCanvas({ querySelector: () => null }), null);
});

test('a legacy vector scene is copied from its canvas', async () => {
  await withBrowser(async () => {
    const scene = {
      width: 380,
      height: 240,
      toDataURL: () => 'data:image/png;base64,AAAA',
    };
    const doc = vectorDocument([scene]);
    const shot = await snapshotArtboard({ doc });
    assert.equal(shot.width, 380);
    assert.equal(shot.height, 240);
    assert.equal(shot.scale, 1);
    assert.ok(shot.dataUrl.startsWith('data:image/png;base64,'));
    const scaled = await snapshotArtboard({ doc, scale: 2 });
    assert.equal(scaled.width, 760);
    assert.equal(scaled.height, 480);
  });
});

test('a zoomed frame uses its layout size without reading the screen rectangle', async () => {
  await withBrowser(async () => {
    const frame = {
      ...fakeFrame(720, 450, []),
      offsetWidth: 1440,
      offsetHeight: 900,
      getBoundingClientRect() {
        assert.fail('layout dimensions are already available');
      },
    };
    const shot = await snapshotArtboard({ frame, doc: fakeDocument() });
    assert.deepEqual([shot.width, shot.height], [1440, 900]);
  });
});

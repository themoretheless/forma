import { describe, expect, it } from 'vitest';
import { evalAstNode, parseFormaExprAst } from '../src/engine/forma-expr';

class Host {
  danger() {
    return 'inherited-called';
  }
}

function scopeWith(items: unknown[], host: unknown) {
  return {
    state: { items: () => items, name: () => '  Ada  ', n: () => 3.14159 },
    props: { host: () => host, own: () => ({ greet: () => 'hi' }) },
    computedLets: {},
    i18n: () => ({}),
  } as never;
}
const run = (source: string, scope: never) => evalAstNode(parseFormaExprAst(source), scope);

describe('method calls in expressions', () => {
  it('cannot reach methods a host object inherits from its class', () => {
    const scope = scopeWith([], new Host());
    expect(run('props.host.danger()', scope)).toBeUndefined();
    expect(run('props.host.toString()', scope)).toBeUndefined();
    expect(run('props.own.greet()', scope)).toBe('hi');
  });

  it('cannot change a state array in place', () => {
    const items = [3, 1, 2];
    const scope = scopeWith(items, null);
    for (const call of ['sort()', 'reverse()', 'push(9)', 'pop()', 'splice(0, 1)', 'fill(0)']) {
      expect(run(`state.items.${call}`, scope)).toBeUndefined();
    }
    expect(items).toEqual([3, 1, 2]);
  });

  it('still calls pure methods of arrays, strings and numbers', () => {
    const items = [3, 1, 2];
    const scope = scopeWith(items, null);
    expect(run('state.items.slice(1)', scope)).toEqual([1, 2]);
    expect(run('state.items.includes(2)', scope)).toBe(true);
    expect(run('state.items.join("-")', scope)).toBe('3-1-2');
    expect(run('state.items.toSorted()', scope)).toEqual([1, 2, 3]);
    expect(items).toEqual([3, 1, 2]);
    expect(run('state.name.trim().toUpperCase()', scope)).toBe('ADA');
    expect(run('state.n.toFixed(2)', scope)).toBe('3.14');
  });
});

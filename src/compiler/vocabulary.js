// @ts-check
// The property names the component compiler knows: for every control, for layout, and for each
// kind of content a control can draw.
import { containerTypes } from './component-layout.js';

export const standard = new Set(
  'key x y width height text fontSize font.size color radius disabled hoverBackground pressedBackground disabledBackground borderWidth borderColor focusBorderColor transitionDuration transition background live'.split(
    ' ',
  ),
);
export const layoutProps = new Set(
  'key cell row column row.span column.span width height minWidth maxWidth minHeight maxHeight transition'.split(
    ' ',
  ),
);
export const visualTypes = new Set([...containerTypes, 'Text', 'TextInput', 'Image', 'Rectangle']);
export const contentProps = new Map(
  Object.entries({
    Frame: ['columns', 'rows', 'gap', 'padding', 'clip', 'radius', 'capture'],
    Row: ['gap', 'padding', 'clip', 'radius', 'capture'],
    Column: ['gap', 'padding', 'clip', 'radius', 'capture'],
    Grid: ['columns', 'rows', 'gap', 'padding', 'clip', 'radius', 'capture'],
    Stack: ['gap', 'padding', 'clip', 'radius', 'capture'],
    Rectangle: ['background', 'radius', 'live'],
    TextInput: [
      'value',
      'placeholder',
      'label',
      'color',
      'placeholderColor',
      'fontSize',
      'font.size',
      'fontFamily',
      'font.family',
      'multiline',
      'readOnly',
      'wrap',
      'lineNumbers',
      'syntax',
      'live',
      'direction',
      'dir',
    ],
    Text: [
      'text',
      'runs',
      'color',
      'fontSize',
      'font.size',
      'fontFamily',
      'font.family',
      'fontWeight',
      'font.weight',
      'wrap',
      'live',
      'direction',
      'dir',
    ],
    Image: ['source', 'color'],
  }).map(([type, props]) => [type, new Set([...layoutProps, ...props])]),
);

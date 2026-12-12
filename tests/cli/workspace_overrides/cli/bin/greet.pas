// A member's `overrides/` first, then the workspace root's, file by file; W0037 checks the
// root's against every package of the workspace
uses
  Puy.Resources;

const
  Names: array[0..2] of string = ('page', 'footer', 'header');

for var Name in Names do
  Write(TResources.ReadAllText('@acme/core/templates/' + Name + '.html'));

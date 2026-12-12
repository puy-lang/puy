// In a package, `{$I}` reads only files under the package root (docs/spec/directives.md 5): the
// file exists, but is outside
{$I ../outside.inc}
WriteLn(1);

// puy-test: test-fs
program OsExecutablePath;

// The fixed host reports a different path for each form, so the default (no resolving) and
// ResolveLinks = True are both seen to reach the host (spec/stdlib/Puy.OS/README.md 2.2).

uses
  Puy.OS;

begin
  WriteLn(GetExecutablePath);
  WriteLn(GetExecutablePath(False));
  WriteLn(GetExecutablePath(True));
end.

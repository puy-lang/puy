// A script cannot use an internal unit of the standard library (E2508): the note names the
// public unit that wraps it, and its names are the error type (no E0700 follows).
uses System.SysUtils.Native;
WriteLn(System.SysUtils.Native.PathKind('a', True));
WriteLn(PathKind('a', True));

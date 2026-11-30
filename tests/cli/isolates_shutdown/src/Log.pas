unit Log;

// Tells which isolate runs its finalization (docs/spec/isolates.md 12.6, 13.2), in the isolates
// that set Report.

interface

uses
  System.SysUtils, Puy.Isolates;

var
  Report: Boolean;

implementation

finalization
  if not Report then
    Exit;
  if TIsolate.IsMain then
    WriteLn('finalization of the main isolate')
  else
    WriteLn('finalization of isolate ', TIsolate.Number);
end.

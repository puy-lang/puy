// Delphi's locks of threads lead to TMutex in Puy.Tasks, and their units to Puy.Tasks and
// Puy.Isolates (docs/spec/tasks.md 7.2).
program LocksUnavailable;

uses
  System.SyncObjs;

var
  CS: TCriticalSection;
begin
  TMonitor.Enter(nil);
end.

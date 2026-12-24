program ClockNotify;

// The clock of the run is moved by hand from JavaScript (docs/spec/web.md 4.11; the driver is
// the section clock of web/run.mjs, whose lines start with "[js]"): 999 ms do not wake a task
// sleeping 1 s, and 1 ms more wakes it once. The program reads the times of that clock.

uses System.SysUtils, System.Diagnostics, Puy.Tasks;

begin
  var Clock := TStopwatch.StartNew;
  WriteLn('start: ', TInstant.Now.ToString);
  var Reminder := TTask.Future(
    procedure
    begin
      Sleep(1000);
      WriteLn('reminder: 1 second passed');
    end);
  WriteLn('waiting');
  Reminder.Wait;
  WriteLn('elapsed: ', Clock.ElapsedMilliseconds, ' ms');
  WriteLn('end: ', TInstant.Now.ToString);
end.

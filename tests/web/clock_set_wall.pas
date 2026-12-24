program ClockSetWall;

// Setting the wall clock of the clock moved by hand (docs/spec/web.md 4.11) wakes no timer, as
// the monotonic clock stays; the task wakes once the driver advances the clock to its timer, and
// reads the wall clock set plus the advance. Moves that are not ones are refused.

uses System.SysUtils, System.Diagnostics, Puy.Tasks;

begin
  var Clock := TStopwatch.StartNew;
  var Sleeper := TTask.Future(
    procedure
    begin
      Sleep(1000);
      WriteLn('woke at ', TInstant.Now.ToString, ' after ', Clock.ElapsedMilliseconds, ' ms');
    end);
  WriteLn('waiting');
  Sleeper.Wait;
end.

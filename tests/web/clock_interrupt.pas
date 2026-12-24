program ClockInterrupt;

// The grace period after `run.interrupt()` is real time under the clock moved by hand
// (docs/spec/web.md 4.11): the driver never moves the clock, and the task left sleeping in its
// `finally` is reported once 200 ms of real time have passed.

uses System.SysUtils, Puy.Signals, Puy.Tasks;

begin
  TSignals.ShutdownGrace := 200;
  TTask.Detached(
    procedure
    begin
      try
        Sleep(100000);
      finally
        Sleep(100000);
      end;
    end);
  WriteLn('waiting');
  Sleep(100000);
  WriteLn('not reached');
end.

// puy-test: clock=0
program SignalsShutdownGraceZero;

// A grace period of 0 (TSignals.ShutdownGrace) does not wait for the tasks canceled at the end
// of the program: the task left is reported at once, and the program ends without its
// finishing stage.
uses
  System.SysUtils, Puy.Signals, Puy.Tasks;

begin
  TSignals.ShutdownGrace := 0;
  TTask.Detached(
    procedure
    begin
      try
        Sleep(100000);
      finally
        Sleep(100000);
      end;
    end);
  Sleep(10);
  WriteLn('main ends');
end.

unit Starter;

interface

uses
  System.SysUtils, Puy.Tasks;

implementation

initialization
  TTask.Future(
    procedure
    begin
      try
        WriteLn('started in initialization');
        Sleep(100000);
      finally
        WriteLn('canceled at the end of main');
      end;
    end);

finalization
  try
    TTask.Future(procedure begin WriteLn('not reached') end);
  except
    on E: EInvalidOperation do
      WriteLn('finalization: ', E.Message);
  end;
end.

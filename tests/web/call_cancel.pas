program CallCancel;

// TBrowser.Run ends with the cancellation of its task (docs/design/wasm.md 4.8; the script
// `call_cancel` of crates/puy-testsuite/web/run.mjs): the call being run is canceled and
// rejected with ECanceledError, Run raises it, and a second Run takes the next calls until Stop.
// A second Run while one runs is refused.

uses
  Puy.Browser,
  Puy.Isolates,
  Puy.Tasks,
  System.JSON,
  System.SysUtils;

var
  Started: TChannel<Boolean>;

function Print(const Args: TJSONArray): TJSONValue;
begin
  WriteLn(Args[0].Value);
  Result := nil;
end;

function Hang(const Args: TJSONArray): TJSONValue;
begin
  Started.Send(True);
  // Waits until canceled
  TChannel<Boolean>.Create.Receive;
  Result := nil;
end;

function Stop(const Args: TJSONArray): TJSONValue;
begin
  TBrowser.Stop;
  Result := nil;
end;

begin
  Started := TChannel<Boolean>.Create;
  TBrowser.Expose('print', Print);
  TBrowser.Expose('hang', Hang);
  TBrowser.Expose('stop', Stop);
  var Runner := TTask.Future(
    procedure
    begin
      TBrowser.Run;
    end
  );
  Started.Receive;
  try
    TBrowser.Run;
  except
    on E: Exception do
      WriteLn('second Run: ', E.ClassName, ': ', E.Message);
  end;
  Runner.Cancel;
  try
    Runner.Wait;
  except
    on E: Exception do
      WriteLn('Run: ', E.ClassName);
  end;
  TBrowser.Run;
  WriteLn('done');
end.

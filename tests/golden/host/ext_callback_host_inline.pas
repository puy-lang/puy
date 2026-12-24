// puy-test: test-ext, clock=0, mono=0, mono-step=0
program ExtCallbackHostInline;

// Host I/O inside an extension callback completes inline even with another task alive.
uses
  System.SysUtils, Puy.Tasks, TestExt, TestExt.Host;

begin
  var T := TTask.Future(
    procedure
    begin
      Sleep(10);
    end);
  TTask.Yield;
  WriteLn(Apply(function(X: Integer): Integer
    begin
      Result := InlineOrLater(X);
    end, 41));
  T.Wait;
end.

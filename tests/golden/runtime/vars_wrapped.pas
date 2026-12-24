// puy-test: variable-dump, skip-web
// The cause of an exception that wraps it has its values, also inside a handler that would have
// kept the cause itself; a variable a nested routine assigned has its value during the call.
program vars_wrapped;

uses
  System.SysUtils;

type
  EApp = class(Exception);

function ReadPort(const Text: string): Integer;
begin
  Result := StrToInt(Text);
end;

procedure Load(Line: Integer);
var
  Port: Integer;

  procedure Init;
  begin
    Port := Line * 2;
    WriteLn(ReadPort('x'));
  end;

begin
  try
    Init;
  except
    on E: EConvertError do
      Exception.RaiseOuterException(EApp.Create('bad config'));
  end;
  WriteLn(Port);
end;

begin
  try
    Load(7);
  except
    on E: EConvertError do
      WriteLn('not raised');
  end;
end.

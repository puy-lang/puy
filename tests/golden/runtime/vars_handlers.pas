// puy-test: variable-dump, skip-web
// The values are those of where the exception was raised, also when a handler looked at it and
// let it go on. The frames of an exception a handler kept have none but those still running.
program vars_handlers;

{$WARN unused-value OFF}

uses
  System.SysUtils;

var
  Kept: Exception;

procedure Parse(const Text: string);
var
  Value: Integer;
begin
  Value := StrToInt(Text);
  WriteLn(Value);
end;

procedure Logged(Depth: Integer);
begin
  try
    Parse('x');
  except
    on E: ERangeError do
      WriteLn('not this one');
    on E: Exception do
    begin
      Depth := Depth + 1;
      WriteLn('logged ', E.Message);
      raise;
    end;
  end;
end;

procedure KeepIt(Depth: Integer);
var
  I: Integer;
begin
  for I := 1 to 3 do
    try
      Parse('y');
    except
      on E: EConvertError do
        Kept := E;
    end;
  Depth := 10;
  try
    raise Kept;
  finally
    Depth := 11;
    Logged(Depth);
  end;
end;

// Raised again through another variable, from the clause that caught it
procedure Alias(Depth: Integer);
var
  Saved: Exception;
begin
  try
    Parse('z');
  except
    on E: EConvertError do
    begin
      Saved := E;
      raise Saved;
    end;
  end;
end;

begin
  try
    KeepIt(1);
  finally
    Alias(2);
  end;
end.

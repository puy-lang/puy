// The names of `System` are written as declared when they are unqualified or qualified with
// `System`; members and names qualified with another unit keep their spelling.
program Builtins;

uses
  Shapes,
  System.SysUtils;

type
  TValues = TArray<Integer>;
  TErrorClass = class(Exception);

var
  Count: LongInt;
  Ratio: Extended;
  Values: TValues;
  Name: system.UTF8String;
  Flag: system.Boolean;

begin
  Count := Length(Values) + system.Length('abc') + Values.length;
  Ratio := Sqrt(2.0) * Pi;
  if Assigned(nil) or True then
    WriteLn(inttostr(Count), sLineBreak, High(Values));
  SetLength(Values, 3);
  Inc(Count);
  Shapes.writeln(Count);
  try
    raise EConvertError.Create('bad');
  except
    on E: Exception do
      WriteLn(e.message);
  end;
  Halt(ExitCode);
end.

// The names of `System` are written as declared when they are unqualified or qualified with
// `System`; members and names qualified with another unit keep their spelling.
program Builtins;

uses
  System.SysUtils, Shapes;

type
  TValues = tarray<integer>;
  TErrorClass = class(exception);

var
  Count: longint;
  Ratio: extended;
  Values: TValues;
  Name: system.utf8string;
  Flag: system.boolean;

begin
  Count := length(Values) + system.length('abc') + Values.length;
  Ratio := sqrt(2.0) * pi;
  if assigned(nil) or true then
    writeln(inttostr(Count), slinebreak, high(Values));
  setlength(Values, 3);
  inc(Count);
  Shapes.writeln(Count);
  try
    raise econverterror.Create('bad');
  except
    on E: exception do
      writeln(e.message);
  end;
  halt(exitcode);
end.

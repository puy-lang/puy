program StdlibConsoleCopyFrom;

// CopyFrom(TConsole.Input) copies the bytes ReadLn has not read, to the end of the input, as
// they are (docs/spec/stdlib/Puy.Console/README.md 4).

uses
  System.SysUtils, System.Classes, Puy.Console;

var
  S: string;
begin
  ReadLn(S);
  var M := TMemoryStream.Create;
  WriteLn(S, ': ', M.CopyFrom(TConsole.Input));
  for var B in M.ToBytes do
    Write(B, ' ');
  WriteLn(Eof);
end.

program TStringsLoadConsole;

// Load only the lines remaining on standard input after ReadLn.

uses
  System.Classes, Puy.Console;

var
  S: string;
begin
  ReadLn(S);
  var Lines := TStringList.Create;
  Lines.LoadFromStream(TConsole.Input);
  WriteLn(S, ': ', Lines.Count, ' ', Lines[0], ' ', Lines[1], ' ', Eof);
  Lines.Free;
end.

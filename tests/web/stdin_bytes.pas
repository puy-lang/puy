program StdinBytes;

// The stream TConsole.Input reads the bytes of the pipe of standard input as they come
// (docs/spec/stdlib/Puy.Console/README.md 3; docs/spec/web.md 4.2): a read gives what is there
// without waiting for its whole count, and ReadLn reads from the same buffer.

uses System.SysUtils, System.Classes, Puy.Console;

function Hex(const B: TBytes; N: Integer): string;
begin
  Result := '';
  for var I := 0 to N - 1 do
    Result := Result + IntToHex(B[I], 2) + ' ';
end;

begin
  var B: TBytes;
  SetLength(B, 16);
  WriteLn('ready');
  var N := TConsole.Input.Read(B, 0, 16);
  WriteLn('read ', N, ' bytes: ', Hex(B, N));
  N := TConsole.Input.Read(B, 0, 16);
  WriteLn('read ', N, ' bytes: ', Hex(B, N));
  WriteLn('line: ', TConsole.ReadLine);
  N := TConsole.Input.Read(B, 0, 16);
  WriteLn('at the end: ', N);
end.

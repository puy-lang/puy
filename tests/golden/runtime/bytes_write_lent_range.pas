// puy-test: merge-stderr
program BytesWriteLentRange;

// Writes must reject a lent byte before emitting any data, but accept both adjacent ranges
// (docs/spec/bytecode.md 2.22, I109, I114, I115).

uses
  System.SysUtils, System.Classes, Puy.Console;

var
  B: TBytes;
  S: TBytesStream;

procedure CheckWrite(Stream: TStream; const Name: string);
begin
  try
    Stream.Write(B, 0, 3);
  except
    on E: EAliasError do
      WriteLn(Name, ' ', E.ClassName, ': ', E.Message);
  end;
  Stream.Write(B, 0, 1);
  Stream.Write(B, 2, 1);
end;

procedure WhileLent(var X: Byte);
begin
  CheckWrite(S, 'stream');
  WriteLn(S.Size, ' ', S.Bytes[0], ' ', S.Bytes[1]);
  CheckWrite(TConsole.Output, 'stdout');
  CheckWrite(TConsole.Error, 'stderr');
end;

begin
  B := [65, 66, 10];
  S := TBytesStream.Create;
  WhileLent(B[1]);
end.

// puy-test: native-only
program PipeEnds;

// Unused ends and ends released independently leave no live Pascal references.
uses
  System.SysUtils, Puy.IO.Pipes;

procedure Unused;
var
  Reader: TPipeReader;
  Writer: TPipeWriter;
begin
  TPipe.Create(Reader, Writer);
end;

begin
  Unused;
  var Reader: TPipeReader;
  var Writer: TPipeWriter;
  TPipe.Create(Reader, Writer);
  Writer := nil;
  var Data: TBytes;
  SetLength(Data, 1);
  WriteLn(Reader.Read(Data, 1));
  TPipe.Create(Reader, Writer);
  Reader := nil;
end.

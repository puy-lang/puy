// puy-test: native-only
program PipeBasic;

// Separate tasks transfer text and a buffer larger than the pipe. Both explicit
// Close and releasing the writing end produce EOF after the buffered bytes.
uses
  System.SysUtils, Puy.IO.Pipes, Puy.Platform, Puy.Tasks;

begin
  WriteLn(TCapabilities.Process);
  var Reader: TPipeReader;
  var Writer: TPipeWriter;
  TPipe.Create(Reader, Writer);
  WriteLn(Reader.CanSeek, ' ', Reader.ReadTimeout, ' ', Writer.WriteTimeout);

  var Input := TTask.Future(
    procedure
    begin
      var Data: TBytes;
      SetLength(Data, 4);
      var Text := '';
      while True do
      begin
        var N := Reader.Read(Data, 1, 3);
        if N = 0 then
          Break;
        for var I := 1 to N do
          Text := Text + Chr(Data[I]);
      end;
      WriteLn(Text);
      WriteLn('EOF: ', Reader.Read(Data, 1, 3));
    end);
  var Output := TTask.Future(
    procedure
    begin
      Writer.WriteText('hello');
      Writer.WriteText(' ');
      Writer.WriteText('pipe');
      Writer.Close;
    end);
  Input.Wait;
  Output.Wait;

  TPipe.Create(Reader, Writer);
  Output := TTask.Future(
    procedure
    begin
      var Data: TBytes;
      SetLength(Data, 192 * 1024);
      Data[0] := 42;
      Data[High(Data)] := 99;
      Writer.Write(Data, Length(Data));
      Writer := nil;
    end);
  var Data: TBytes;
  SetLength(Data, 192 * 1024);
  Reader.ReadBuffer(Data, Length(Data));
  WriteLn(Data[0], ' ', Data[High(Data)], ' ', Reader.Read(Data, 1));
  Output.Wait;
end.

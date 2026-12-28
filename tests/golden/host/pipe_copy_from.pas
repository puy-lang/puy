// puy-test: native-only
program PipeCopyFrom;

// CopyFrom without a count reads a pipe until the writing end closes, over writes that come
// one by one and are longer than the pipe holds.
uses
  System.SysUtils, System.Classes, Puy.IO.Pipes, Puy.Tasks;

begin
  var Reader: TPipeReader;
  var Writer: TPipeWriter;
  TPipe.Create(Reader, Writer);
  var Output := TTask.Future(
    procedure
    begin
      Writer.WriteText('head');
      TTask.Yield;
      var Data: TBytes;
      SetLength(Data, 192 * 1024);
      Data[High(Data)] := 99;
      Writer.WriteBuffer(Data, Length(Data));
      Writer.Close;
    end);
  var M := TMemoryStream.Create;
  WriteLn(M.CopyFrom(Reader), ' ', M.Size);
  Output.Wait;
  var All := M.ToBytes;
  WriteLn(TEncoding.UTF8.GetString(All, 0, 4), ' ', All[4], ' ', All[High(All)]);
end.

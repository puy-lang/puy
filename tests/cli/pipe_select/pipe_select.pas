program PipeSelect;

// Unix select handles pipes. Windows select rejects pipe registration as unsupported.
uses
  System.SysUtils, Puy.IO.Pipes, Puy.Platform, Puy.Tasks;

begin
  Assert(TCapabilities.IOBackend = TIOBackend.Select);
  Assert(TCapabilities.Process);
  var Windows := TOSVersion.Platform = TOSVersion.TPlatform.pfWindows;
  var Reader: TPipeReader;
  var Writer: TPipeWriter;
  try
    TPipe.Create(Reader, Writer);
    Assert(not Windows);
    var Pending := TTask.Future(
      procedure
      begin
        Writer.WriteText('x');
        Writer.Close;
      end);
    var Data: TBytes;
    SetLength(Data, 1);
    Assert(Reader.Read(Data, 1) = 1);
    Assert(Chr(Data[0]) = 'x');
    Assert(Reader.Read(Data, 1) = 0);
    Pending.Wait;
  except
    on E: ENotSupportedException do
      Assert(Windows and (E.ErrorKind = TIOErrorKind.ekUnsupported));
  end;
  WriteLn('select pipe behavior verified');
end.

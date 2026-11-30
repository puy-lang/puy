// puy-test: native-only
program PipePendingClose;

// Closing the same end from another task wakes an already pending read.
uses
  System.SysUtils, System.Classes, Puy.IO.Pipes, Puy.Tasks;

begin
  var Reader: TPipeReader;
  var Writer: TPipeWriter;
  TPipe.Create(Reader, Writer);
  var Pending := TTask.Future(
    procedure
    begin
      var Buffer: TBytes;
      SetLength(Buffer, 1);
      try
        Reader.Read(Buffer, 1);
      except
        on E: EStreamError do WriteLn(E.Message);
      end;
    end);
  TTask.Yield;
  Reader.Close;
  Pending.Wait;
end.

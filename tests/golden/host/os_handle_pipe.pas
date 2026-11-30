// puy-test: native-only, test-ext
program OsHandlePipe;

// The ends of a native anonymous pipe lend their OS handle to an extension; closing the end
// closes the lent handle (docs/design/net.md 10). Handing a pipe over depends on the OS
// (Windows cannot), so it is checked by the native runtime's tests.
uses
  System.SysUtils, System.Classes, Puy.IO, Puy.IO.Pipes, TestExt.OSHandle;

begin
  var Reader: TPipeReader;
  var Writer: TPipeWriter;
  TPipe.Create(Reader, Writer);
  var ReadEnd := Reader.OSHandle;
  var WriteEnd := Writer.OSHandle;
  WriteLn('reader: Detached=', ReadEnd.Detached, ' Closed=', ReadEnd.Closed,
    ' open=', HandleOpen(ReadEnd));
  WriteLn('writer: Detached=', WriteEnd.Detached, ' Closed=', WriteEnd.Closed,
    ' open=', HandleOpen(WriteEnd));
  Writer.Close;
  WriteLn('writer closed: Closed=', WriteEnd.Closed, ' open=', HandleOpen(WriteEnd));
  try
    HandleCheck(WriteEnd);
  except
    on E: EInOutError do WriteLn(E.ClassName, ': ', E.Message);
  end;
  try
    Writer.OSHandle;
  except
    on E: EStreamError do WriteLn(E.ClassName, ': ', E.Message);
  end;
  // A handle outlives the stream that lent it, closed.
  Reader := nil;
  WriteLn('reader released: Closed=', ReadEnd.Closed, ' open=', HandleOpen(ReadEnd));
end.

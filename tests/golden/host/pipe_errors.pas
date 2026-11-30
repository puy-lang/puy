// puy-test: native-only, clock=0
program PipeErrors;

// Verify stream errors, a recoverable read timeout, and an abandoned write
// that makes the stream unusable until it is closed.
uses
  System.SysUtils, System.Classes, Puy.IO.Pipes, Puy.Tasks;

begin
  var Reader: TPipeReader;
  var Writer: TPipeWriter;
  TPipe.Create(Reader, Writer);
  var Data: TBytes;
  SetLength(Data, 1);

  try
    Reader.Write(Data, 1);
  except
    on E: EStreamError do WriteLn(E.Message);
  end;
  try
    Writer.Read(Data, 1);
  except
    on E: EStreamError do WriteLn(E.Message);
  end;
  try
    Reader.Seek(0, TSeekOrigin.soBeginning);
  except
    on E: EStreamError do WriteLn(E.Message);
  end;
  try
    WriteLn(Reader.Size);
  except
    on E: EStreamError do WriteLn(E.Message);
  end;
  try
    Reader.Position := 0;
  except
    on E: EStreamError do WriteLn(E.Message);
  end;
  try
    Reader.ReadTimeout := -2;
  except
    on E: EArgumentOutOfRangeException do WriteLn(E.Message);
  end;
  try
    Writer.WriteTimeout := -2;
  except
    on E: EArgumentOutOfRangeException do WriteLn(E.Message);
  end;

  Reader.ReadTimeout := 50;
  try
    Reader.Read(Data, 1);
  except
    on E: ETimeoutError do WriteLn(E.ClassName);
  end;
  Writer.WriteText('p');
  Reader.ReadTimeout := -1;
  WriteLn('after timeout: ', Reader.Read(Data, 1), ' ', Chr(Data[0]));

  Reader.Close;
  try
    Reader.Read(Data, 1);
  except
    on E: EStreamError do WriteLn(E.Message);
  end;
  try
    Writer.Write(Data, 1);
  except
    on E: EInOutError do WriteLn(E.ErrorKind, ': ', E.Message);
  end;

  TPipe.Create(Reader, Writer);
  SetLength(Data, 1024 * 1024);
  // Consume the registration's initial writable notification before the timed write.
  Writer.WriteText('p');
  Writer.WriteTimeout := 50;
  try
    Writer.Write(Data, Length(Data));
  except
    on E: ETimeoutError do WriteLn(E.ClassName);
  end;
  try
    Writer.Write(Data, 1);
  except
    on E: EStreamError do WriteLn(E.Message);
  end;
  Writer.Close;
  Writer.Close;

  TPipe.Create(Reader, Writer);
  Writer.WriteText('p');
  try
    TTask.WithTimeout(50,
      procedure
      begin
        Writer.Write(Data, Length(Data));
      end);
  except
    on E: ETimeoutError do WriteLn('outer ', E.ClassName);
  end;
  try
    Writer.WriteTimeout := -1;
  except
    on E: EStreamError do WriteLn(E.Message);
  end;

  TPipe.Create(Reader, Writer);
  Writer.WriteText('p');
  var Pending := TTask.Future(
    procedure
    begin
      Writer.Write(Data, Length(Data));
    end);
  TTask.Yield;
  Pending.Cancel;
  try
    Pending.Wait;
  except
    on E: ECanceledError do WriteLn(E.ClassName);
  end;
  try
    Writer.Write(Data, 1);
  except
    on E: EStreamError do WriteLn(E.Message);
  end;
end.

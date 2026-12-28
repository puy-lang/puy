program PipesFake;

// Pipe ends handed to children that are fakes of the page (docs/spec/web.md 4.12; `PIPE_FAKES` of
// run.mjs): whatever `spawn` gives, both ends see an end, and a start that fails closes them.

uses
  Puy.IO,
  Puy.IO.Pipes,
  Puy.Process,
  System.Classes,
  System.SysUtils;

// Starts Name with both ends handed over, writes to it and reads what it says.
procedure Talk(const Name: string);
begin
  Write(Name, ': ');
  var InReader, OutReader: TPipeReader;
  var InWriter, OutWriter: TPipeWriter;
  TPipe.Create(InReader, InWriter);
  TPipe.Create(OutReader, OutWriter);
  InWriter.WriteText('hello ');
  var Fake: TChildProcess := nil;
  try
    Fake := TCommand.Create(Name).Stdin(TStdio.FromStream(InReader)).Stdout(
      TStdio.FromStream(OutWriter)
    ).Spawn;
  except
    on E: Exception do
      Write('[', E.ClassName, '] ');
  end;
  InWriter.WriteTimeout := 5000;
  try
    InWriter.WriteText('there');
    var Data: TBytes;
    SetLength(Data, 200000);
    if Name = 'broken' then
      InWriter.Write(Data, Length(Data));
    InWriter.Close;
  except
    on E: EInOutError do
      Write('[', E.ErrorKind, '] ');
  end;
  OutReader.ReadTimeout := 5000;
  Write('"', TStreamReader.Create(OutReader).ReadToEnd, '"');
  if Fake <> nil then
    Write(' ', Fake.Wait.ToString);
  WriteLn;
end;

begin
  Talk('bare');
  Talk('echo');
  Talk('broken');
  Talk('failing');
  Talk('locked');
  Talk('same');
  Talk('refused');
end.

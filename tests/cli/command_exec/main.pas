program Main;

// The program that replaces this one has its standard streams and its exit code. What was written
// before comes first, and nothing of this program runs any more.
uses
  Puy.Process;

type
  TNoisy = class(TRefObject)
    destructor Destroy; override;
  end;

destructor TNoisy.Destroy;
begin
  WriteLn('destroyed');
end;

begin
  var Noisy := TNoisy.Create;
  Write('before ');
  try
    TCommand.Create('/bin/sh').Args(['-c', 'read line; echo "after $line"; exit 7']).Exec;
  finally
    WriteLn('finally');
  end;
end.

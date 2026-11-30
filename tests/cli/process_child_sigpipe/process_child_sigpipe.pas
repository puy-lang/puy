program ProcessChildSigpipe;

// A non-interactive shell cannot restore a signal that was ignored on entry. If the
// runtime fails to reset SIGPIPE to its default, the shell survives the kill and exits 3.
uses
  Puy.Process;

begin
  var Status := TCommand.Create('/bin/sh').Arg('-c').Arg('kill -s PIPE $$; exit 3').Status;
  WriteLn(Status.Kind, ' ', Status.Signal, ' ', Status.ToString);
end.

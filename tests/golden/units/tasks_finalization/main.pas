// puy-test: clock=0
// A task started in <init> runs during <main> and is canceled at its end; a task cannot start in
// the finishing stage (docs/spec/tasks.md 4): finalization runs after every task has finished.
program Main;

uses Starter, Puy.Tasks;

begin
  WriteLn('main');
  TTask.Yield;
  WriteLn('main ends');
end.

unit greet_test;

// Uses the script next to it

interface

implementation

uses greet;

[Test]
procedure GreetsByName;
begin
  Assert(Greet(TGreeting.Hello, 'puy') = 'hello, puy');
  Assert(Greet(TGreeting.Bye, 'puy') = 'bye, puy');
end;

end.

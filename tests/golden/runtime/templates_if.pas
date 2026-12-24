program TemplatesIf;

// The conditions of `if` (docs/spec/stdlib/Puy.Templates/README.md 3.1): the operators, how they
// bind, and what is true.

uses
  Puy.Templates, System.SysUtils;

type
  TState = (Open, Closed);

procedure Show(const Condition: string; const Vars: array of const);
begin
  var T := TTemplate.Parse('{% if ' + Condition + ' %}yes{% else %}no{% endif %}');
  WriteLn(Condition, ' => ', T.Render(Vars));
end;

procedure ShowAll(const Vars: array of const);
begin
  var Conditions: TArray<string> := [
    'one',
    'zero',
    'empty',
    'text',
    'list',
    'nolist',
    'missing',
    'missing.x',
    'state',
    'not one',
    'not not one',
    'one and zero or two',
    'zero and one or two',
    'two or one and zero',
    'not zero and one',
    'not one == two',
    'one == 1.0',
    'one == "1"',
    'one != two',
    'one < two',
    'two > one',
    'one <= 1',
    'one >= 1',
    'one >= 2',
    'one < text',
    'one >= text',
    '"abc" < "abd"',
    'text|length == 3',
    'text|upper == "ABC"',
    'one in list',
    'two not in list',
    '9 in list',
    '9 not in list',
    'one not in text',
    '"b" in text',
    'not one in list',
    'one in missing',
    'one not in missing',
    'missing is None',
    'one is not None',
    'missing == None',
    'empty == None',
    'yes is True',
    'yes == True',
    'one == True',
    'state == "open"',
    '"Closed" == state',
    'state != "closed"'
  ];
  for var C in Conditions do
    Show(C, Vars);
end;

begin
  var L: TArray<Integer> := [1, 2];
  var None: TArray<Integer> := [];
  ShowAll(['one', 1, 'two', 2, 'zero', 0, 'empty', '', 'text', 'abc', 'list', L, 'nolist', None,
      'yes', True, 'state', TState.Open]);
  var T := TTemplate.Parse(
      '{% if n == 1 %}one{% elif n == 2 %}two{% elif n == 3 %}three{% endif %};');
  WriteLn(T.Render(['n', 1]), T.Render(['n', 2]), T.Render(['n', 3]), T.Render(['n', 4]));
end.

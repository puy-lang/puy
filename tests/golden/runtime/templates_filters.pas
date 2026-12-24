program TemplatesFilters;

// The built-in filters of Puy.Templates (docs/spec/stdlib/Puy.Templates/README.md chapter 5),
// except the dates (templates_dates) and what is safe (templates_escape).

uses
  Puy.Templates, System.Generics.Collections, System.SysUtils;

type
  TRow = record
    Name: string;
    Rank: Integer;
  end;

procedure Show(const Expressions: TArray<string>; const Vars: array of const);
begin
  for var E in Expressions do
    WriteLn(E, ' => [',
        TTemplate.Parse('{% autoescape off %}{{ ' + E + ' }}{% endautoescape %}').Render(Vars)
            .Replace(#10, '\n'), ']');
end;

function Row(const Name: string; Rank: Integer): TRow;
begin
  Result := Default(TRow);
  Result.Name := Name;
  Result.Rank := Rank;
end;

begin
  var L: TArray<string> := ['x', 'y', 'z'];
  var Empty: TArray<string> := [];
  Show(['1|add:2', '"5"|add:"3"', '5|add:"-3"', '1.5|add:1', '"a"|add:"b"', '1|add:"x"',
      'c|add:1', 'c|add:0.5', 'l|add:l|join:""', 'none|add:1', 'big|add:1'],
      ['l', L, 'c', Currency(1.25), 'big', High(Int64)]);
  Show(['"éa b"|capfirst', '""|capfirst', '"it''s o''NEIL x2y"|title', '"Éa"|lower', '"éa"|upper',
      '"a b c"|cut:" "', '"abc"|cut:""'], []);
  Show(['none|default:"d"', '0|default:"d"', '""|default:"d"', '1|default:"d"',
      'none|default_if_none:"d"', '0|default_if_none:"d"', '1|yesno', '0|yesno', 'none|yesno',
      '1|yesno:"a,b"', 'none|yesno:"a,b"', 'none|yesno:"a,b,c"', '1|yesno:"a"'], []);
  Show(['l|first', 'l|last', 'e|first', '"abc"|first', '"a😀"|last', 'l|length', '"a😀"|length',
      '5|length', 'none|length', 'l|join:", "', 'e|join:","', '5|join:","'], ['l', L, 'e', Empty]);
  Show(['"abcdef"|slice:":2"', '"abcdef"|slice:"2:"', '"abcdef"|slice:"-2:"',
      '"abcdef"|slice:"1:-1"', '"abcdef"|slice:"::2"', '"abcdef"|slice:"::-1"',
      '"abcdef"|slice:"-1:-9:-2"', '"abcdef"|slice:2', '"abcdef"|slice:"9:"',
      '"abcdef"|slice:"x"', '"abcdef"|slice:"::0"', '"abcdef"|slice:"::9223372036854775807"',
      'l|slice:"1:"|join:""'], ['l', L]);
  Show(['34|floatformat', '34.25|floatformat', '34.0|floatformat:2', '34.0|floatformat:-2',
      '0.005|floatformat:2', '1.005|floatformat:2', '-0.004|floatformat:2', '999.96|floatformat',
      '"3.14159"|floatformat:3', '1234567.891|floatformat:"2g"', '-1234|floatformat:"g"',
      '-1234|floatformat:"0g"', '"x"|floatformat', 'none|floatformat', '1.5|floatformat:"x"',
      '1.5|floatformat:201', 'big|floatformat:1', 'tiny|floatformat:-3', 'c|floatformat:1'],
      ['big', 1.5e22, 'tiny', 1e-7, 'c', Currency(1.25)]);
  Show(['1|pluralize', '2|pluralize', '0|pluralize', '2|pluralize:"es"', '1|pluralize:"y,ies"',
      '2|pluralize:"y,ies"', 'l|pluralize', '"1"|pluralize', '1.5|pluralize', 'none|pluralize',
      '2|pluralize:"a,b,c"', '21|divisibleby:7', '21|divisibleby:4', '"21"|divisibleby:"7"',
      'low|divisibleby:-1'], ['l', L, 'low', Low(Int64)]);
  Show(['"abcd"|truncatechars:3', '"abc"|truncatechars:3', '"😀😀😀"|truncatechars:2',
      '"abc"|truncatechars:0', '"abc"|truncatechars:"x"', '"a  b c"|truncatewords:2',
      '"a  b"|truncatewords:2', '"a  b"|truncatewords:0', '" a  b "|wordcount'], []);
  Show(['t|linebreaks', 't|linebreaksbr', '""|linebreaks'], ['t', 'a'#13#10#10#10'b'#10'c']);
  Show(['"<p>a<b>b</b> < c<br/>"|striptags', '"a<!-- <x> -->b"|striptags',
      '"<<b>script>x"|striptags', '"a <b"|striptags', '"a<"|striptags'], []);
  Show(['"a/b c&é"|urlencode', '"a/b"|urlencode:""', 'q|escapejs'], ['q', 'a''"<&>'#10'é\']);

  // Long texts, whose time is in proportion to their length
  var Long := StringOfChar('w', 1) + ' ';
  while Length(Long) < 50000 do
    Long := Long + Long;
  var Open := '<!--x>';
  while Length(Open) < 100000 do
    Open := Open + Open;
  WriteLn(TTemplate.Parse('{{ w|wordcount }} {{ w|truncatewords:2 }} {{ w|slice:"::-1"|length }} ' +
      '{{ o|striptags|length }}').Render(['w', Long, 'o', Open]));

  // The sort is stable, by a member, an index or a path
  var Rows: TArray<TRow> := [Row('b', 2), Row('a', 1), Row('c', 1)];
  var T := TTemplate.Parse(
      '{% for r in rows|dictsort:"rank" %}{{ r.name }}{% endfor %} ' +
      '{% for r in rows|dictsortreversed:"rank" %}{{ r.name }}{% endfor %} ' +
      '{% for r in rows|dictsort:"name" %}{{ r.name }}{% endfor %} ' +
      '[{{ rows|dictsort:"nothing" }}{{ 5|dictsort:"x" }}]');
  WriteLn(T.Render(['rows', Rows]));
  // The items of a dictionary: 0 is the key and 1 the value
  var D := TDictionary<string, Integer>.Create;
  D.Add('b', 1);
  D.Add('a', 2);
  WriteLn(TTemplate.Parse('{% for p in d.items|dictsort:0 %}{{ p.0 }}{{ p.1 }}[{{ p.2 }}]{% endfor %} ' +
      '{% for k, v in d.items|dictsort:1 %}{{ k }}{% endfor %}').Render(['d', D]));
  D.Free;
end.

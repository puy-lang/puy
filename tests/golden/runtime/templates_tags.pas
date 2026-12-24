program TemplatesTags;

// The tags of Puy.Templates (docs/spec/stdlib/Puy.Templates/README.md chapter 3): what each
// writes, their variables and scopes, and text that only looks like a tag.

uses
  Puy.Templates, System.SysUtils;

procedure Show(const Source: string; const Vars: array of const);
begin
  WriteLn(Source.Replace(#10, '\n'), ' => ', TTemplate.Parse(Source).Render(Vars).Replace(#10, '\n'));
end;

begin
  var L: TArray<Integer> := [1, 2, 3];
  var None: TArray<Integer> := [];

  WriteLn('-- text, comments');
  Show('', []);
  Show('{ a } {{ x }}} }} %} {', ['x', 1]);
  Show('{{x}}{{  x  }}{# note #}', ['x', 1]);
  Show('{{ x'#10' }} {# a'#10'b #} {{ x', ['x', 1]);
  Show('a{% comment "why" %}{% bad %}{{ {% endcomment %}b', []);
  Show('{% verbatim %}{{ x }}{% if %}{# c #}{% endverbatim %}{{ x }}', ['x', 1]);
  Show('{% verbatim v %}{% endverbatim %}{% endverbatim v %}', []);
  Show('[{% verbatim %}{% endverbatim %}]', []);

  WriteLn('-- for');
  Show('{% for i in l %}{{ forloop.counter }}{{ forloop.counter0 }}{{ forloop.revcounter }}' +
      '{{ forloop.revcounter0 }}{{ forloop.first }}{{ forloop.last }}{{ forloop.length }} ' +
      '{% endfor %}[{{ i }}{{ forloop }}]', ['l', L]);
  Show('{% for i in l reversed %}{{ i }}{% empty %}none{% endfor %}', ['l', L]);
  Show('{% for i in l %}{{ i }}{% empty %}none{% endfor %}', ['l', None]);
  Show('{% for i in missing %}{{ i }}{% empty %}none{% endfor %}', []);
  Show('{% for a in l %}{% for b in l %}{{ forloop.parentloop.counter }}{{ forloop.counter }} ' +
      '{% endfor %}{% endfor %}', ['l', L]);
  Show('{% for c in s %}{{ c }},{% endfor %}', ['s', 'a😀b']);
  var Pairs: TArray<TArray<Integer>> := [[1, 2], [3, 4]];
  Show('{% for a,b in p %}{{ a }}{{ b }};{% endfor %}{% for a , b in p %}{{ b }}{% endfor %}',
      ['p', Pairs]);

  WriteLn('-- with, autoescape, spaceless');
  Show('{% with a=1 b=x|upper %}{{ a }}{{ b }}{% endwith %}[{{ a }}]', ['x', 'q']);
  Show('{% with x|upper as b %}{{ b }}{% endwith %}', ['x', 'q']);
  // Every value is read before the first name is set
  Show('{% with a=2 b=a %}{{ a }}{{ b }}{% endwith %}', ['a', 1]);
  Show('{% autoescape off %}{{ x }}{% autoescape on %}{{ x }}{% endautoescape %}{{ x }}' +
      '{% endautoescape %}{{ x }}', ['x', '<']);
  Show('{% spaceless %} <a> '#10' <b>x </b> </a> y{% endspaceless %}', []);

  WriteLn('-- cycle');
  Show('{% for i in l %}{% cycle "a" "<b>" x %}{% endfor %}', ['l', L, 'x', '<c>']);
  Show('{% for a in l %}{% for b in l %}{% cycle 1 2 %}{% endfor %} {% endfor %}', ['l', L]);
  Show('{% for i in l %}{% cycle "a" "b" as z %}{{ z }}{% endfor %}[{{ z }}]', ['l', L]);
  Show('{% cycle "a" "b" as z silent %}{{ z }}{% cycle z %}{{ z }}{% cycle z %}{{ z }}', []);

  WriteLn('-- firstof');
  Show('{% firstof none x "z" %}{% firstof none "<i>" %}{% firstof none %}', ['x', '<']);
  Show('{% firstof none x as v %}[{{ v }}]', ['x', '<']);
end.

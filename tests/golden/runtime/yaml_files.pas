program YamlFiles;

// Files in the forms of GitHub Actions, Kubernetes and Compose, written for this test, are read
// as such programs read them: `on` stays a key, the script keeps its lines, each document is a
// value of its own, and the shared settings are merged.
uses
  Puy.Yaml,
  System.SysUtils;

const
  Workflow =
      'name: Build'#10 +
      ''#10 +
      '# Run on pushes and by hand'#10 +
      'on:'#10 +
      '  push:'#10 +
      '    branches: [main, "release/**"]'#10 +
      '  workflow_dispatch:'#10 +
      ''#10 +
      'permissions: {contents: read}'#10 +
      ''#10 +
      'jobs:'#10 +
      '  test:'#10 +
      '    runs-on: ${{ matrix.os }}'#10 +
      '    strategy:'#10 +
      '      matrix:'#10 +
      '        os: [linux, windows]'#10 +
      '        version: ["1.10", 1.9]'#10 +
      '    steps:'#10 +
      '      - uses: example/checkout@v1'#10 +
      '      - name: Test   # all of them'#10 +
      '        if: github.event_name == ''push'' && !cancelled()'#10 +
      '        run: |'#10 +
      '          for t in a b; do'#10 +
      '            ./run "$t"  # one'#10 +
      '          done'#10 +
      ''#10 +
      '          echo "ok: $?"'#10 +
      '        env:'#10 +
      '          CI: true'#10;
  Manifests =
      '---'#10 +
      'apiVersion: v1'#10 +
      'kind: ConfigMap'#10 +
      'metadata:'#10 +
      '  name: shop-config'#10 +
      'data:'#10 +
      '  retries: "3"'#10 +
      '  motd: >-'#10 +
      '    Welcome to'#10 +
      '    the shop.'#10 +
      '---'#10 +
      '# The server'#10 +
      'apiVersion: apps/v1'#10 +
      'kind: Deployment'#10 +
      'metadata: {name: shop, labels: {app: shop}}'#10 +
      'spec:'#10 +
      '  replicas: 2'#10 +
      '  template:'#10 +
      '    spec:'#10 +
      '      containers:'#10 +
      '      - name: server'#10 +
      '        image: registry.example.com:5000/shop:1.4'#10 +
      '        args: ["--port", "8080"]'#10 +
      '        ports:'#10 +
      '        - containerPort: 8080'#10 +
      '          protocol: TCP'#10 +
      '        resources:'#10 +
      '          limits: {cpu: 500m, memory: 1Gi}'#10;
  Compose =
      'x-common: &common'#10 +
      '  restart: unless-stopped'#10 +
      '  environment: &env'#10 +
      '    TZ: Asia/Tokyo'#10 +
      '    DEBUG: "false"'#10 +
      ''#10 +
      'services:'#10 +
      '  web:'#10 +
      '    <<: *common'#10 +
      '    image: example/web'#10 +
      '    ports:'#10 +
      '      - "80:80"'#10 +
      '      - 127.0.0.1:8080:8080'#10 +
      '    environment:'#10 +
      '      <<: *env'#10 +
      '      DEBUG: "true"'#10 +
      '  worker:'#10 +
      '    <<: *common'#10 +
      '    restart: always'#10 +
      '    command: ['#10 +
      '      "work",'#10 +
      '      "--slow",'#10 +
      '    ]'#10 +
      'volumes:'#10 +
      '  data:'#10;

begin
  var W := TYaml.Parse(Workflow).AsMapping;
  WriteLn(W['on'].AsMapping['workflow_dispatch'].KindName);
  WriteLn(TYaml.Parse(Workflow, TYamlVersion.yv11).AsMapping.ContainsKey('on'));
  for var Branch in W['on'].AsMapping['push'].AsMapping['branches'].AsSequence do
    WriteLn(Branch.AsString);
  var Job := W['jobs'].AsMapping['test'].AsMapping;
  WriteLn(Job['runs-on'].AsString);
  for var V in Job['strategy'].AsMapping['matrix'].AsMapping['version'].AsSequence do
    WriteLn(V.KindName, ' ', V.ToYaml);
  var Step := Job['steps'].AsSequence[1].AsMapping;
  WriteLn(
    Step['name'].AsString,
    '; ',
    Step['if'].AsString,
    '; ',
    Step['env'].AsMapping['CI'].AsBoolean
  );
  Write(Step['run'].AsString);

  WriteLn('--');
  for var D in TYaml.ParseAll(Manifests) do
    WriteLn(D.AsMapping['kind'].AsString, ' ', D.AsMapping['metadata'].AsMapping['name'].AsString);
  Write(TYaml.WriteAll(TYaml.ParseAll(Manifests)));

  WriteLn('--');
  Write(TYaml.Parse(Compose).ToYaml);
end.

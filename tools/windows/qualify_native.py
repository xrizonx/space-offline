#!/usr/bin/env python3
"""Operator-only independent parity check. Never writes client or runtime files.
Uses the established Python readers as the reference, not for native execution.
Reports counts/failure categories only; no extracted text or rows in stdout.
Run from an already prepared, locally owned pinned client. Keep data local.
"""
import argparse
import json
import math
import os
from pathlib import Path
import subprocess
import sys
import uuid
from itertools import zip_longest

ROOT = Path(__file__).resolve().parents[2]
sys.path.append(str(ROOT / "tools"))
LIMIT = 512 * 1024 * 1024
SENTINEL = object()

def escape(s):
    return "".join({"\\": "\\\\", "\t": "\\t", "\n": "\\n", "\r": "\\r"}.get(c,
        f"\\u{ord(c):04x}" if ord(c) < 32 or 127 <= ord(c) <= 159 else c) for c in s)

def rows(path, header):
    if path.stat().st_size > LIMIT:
        raise ValueError("Preview file exceeds bound")
    with path.open(encoding="utf-8", newline="") as stream:
        if stream.readline().rstrip("\r\n") != header:
            raise ValueError("Preview header mismatch")
        for line in stream:
            yield tuple(line.rstrip("\r\n").split("\t"))

def compare(actual, expected, name, equal=lambda a,b:a == b):
    count = 0
    for a,b in zip_longest(actual, expected, fillvalue=SENTINEL):
        if a is SENTINEL or b is SENTINEL or not equal(a,b):
            raise ValueError(f"{name}: parity mismatch at row {count+1}")
        count += 1
    print(f"PASS: {name}, {count} rows", flush=True)

def numbers(a,b):
    return a[:2] == b[:2] and math.isfinite(float(a[2])) and float(a[2]) == float(b[2])

def typedogma_rows(dogma, kind):
    for key,row in dogma.table("typedogma").rows():
        if kind == "attrs":
            for e in row["dogmaAttributes"]:
                yield str(key),str(e["attributeID"]),str(e["value"])
        else:
            for ordinal,e in enumerate(row["dogmaEffects"]):
                yield str(key),str(e["effectID"]),str(int(e["isDefault"])),str(ordinal)

def skill_rows(dogma):
    for key,row in dogma.table("requiredskillsfortypes").rows():
        for skill,level in sorted(row["skills"].items()):
            yield str(key),str(skill),str(level)

def skill_equal(a,b):
    return len(a)==len(b)==9 and a[:3]==b[:3] and a[7:]==b[7:] and all(
        math.isfinite(float(x)) and float(x)==float(y) for x,y in zip(a[3:7],b[3:7]))
def runtime_skill_rows(lines):
    for line in lines:
        line=line.rstrip("\r\n")
        if line and not line.startswith("#"):
            yield tuple(line.split("\t"))
def type_equal(a,b):
    if not a or not b or a[0]!=b[0] or len(a)!=len(b):
        return False
    if a[0]=="type":
        if len(a)!=14 or a[:6]!=b[:6] or a[10:12]!=b[10:12] or a[13]!=b[13]:
            return False
        def attributes(s):
            return {int(k):float(v) for k,v in (x.split("=") for x in s.split(";") if x)}
        return all(float(x)==float(y) for x,y in zip(a[6:10],b[6:10])) and attributes(a[12])==attributes(b[12])
    if a[0]=="attribute":
        return len(a)==4 and a[:2]==b[:2] and float(a[2])==float(b[2]) and a[3]==b[3]
    return a==b
def classic_rows(client, resource):
    table = client.load(resource)
    for key,row in table.items():
        value = row.unwrap(depth=48) if hasattr(row,"unwrap") else row
        # Match JSON's string-keyed object representation.
        yield [key,json.loads(json.dumps(value,ensure_ascii=False,allow_nan=False))]

def classic_actual(path):
    if path.stat().st_size > LIMIT:
        raise ValueError("Classic preview exceeds bound")
    with path.open(encoding="utf-8") as stream:
        for line in stream:
            yield json.loads(line)

def same_json(a,b):
    # Equality of the decoded semantics, not whitespace or dictionary order.
    if type(a) is bool or type(b) is bool:
        return type(a) is type(b) and a == b
    if isinstance(a,dict) and isinstance(b,dict):
        return a.keys() == b.keys() and all(same_json(a[k],b[k]) for k in a)
    if isinstance(a,list) and isinstance(b,list):
        return len(a)==len(b) and all(same_json(x,y) for x,y in zip(a,b))
    return a == b

def native(binary,cmd,client,id=None):
    args=[str(binary),cmd,str(ROOT),str(client)]
    if id is not None:
        args.append(id)
    # Do not echo resource rows. Native preview commands report only counts.
    result=subprocess.run(args,stdin=subprocess.DEVNULL,stdout=subprocess.PIPE,
                          stderr=subprocess.PIPE,timeout=1800)
    if result.returncode:
        raise ValueError(f"{cmd} refused (exit {result.returncode}); inspect via launcher")
    return result

def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--client",type=Path)
    parser.add_argument("--self-test",action="store_true")
    parser.add_argument("--section",choices=("all","dogma","localization","classic","stock","existing","skills","types","universe","belts","planets","extensions","classic-more","industry","catalogue","dungeon-resources","dungeon-geometry","npc-stations","economy"),default="all")
    args=parser.parse_args()
    if args.self_test:
        assert escape("a\tb\\c\n")=="a\\tb\\\\c\\n"
        assert same_json({"a":1,"b":[True]},{"b":[True],"a":1})
        assert not same_json(True,1)
        assert numbers(("1","2","3.5"),("1","2","3.5"))
        assert skill_equal(("skill","990001","9999","2","180","181","0.5","","Synthetic"),("skill","990001","9999","2.0","180","181","0.5","","Synthetic"))
        print("PASS: parity comparator synthetic fixture")
        return 0
    if args.client is None or os.name!="nt":
        parser.error("Windows and --client are required")
    client=args.client.resolve(strict=True)
    binary=ROOT/"out/windows-build/x86_64-pc-windows-msvc/release/eve-launcher.exe"
    if not binary.is_file():
        raise ValueError("Native launcher missing; extract the complete preview")
    import fsd
    import dogma
    import loctable
    local=fsd.Client(str(client),str(client.parent/"ResFiles"))
    checks=("existing","stock","localization","dogma","types","skills","classic","universe","belts","planets","extensions","classic-more","industry","catalogue","dungeon-resources","dungeon-geometry","npc-stations","economy") if args.section=="all" else (args.section,)
    failed=0
    for section in checks:
        try:
            if section=="existing":
                native(binary,"native-conversion-check",client)
                print("PASS: existing installation")
            elif section=="stock":
                native(binary,"client-stock-plan",client)
                print("PASS: all stock backup transformations")
            elif section=="localization":
                id=uuid.uuid4().hex
                native(binary,"semantic-localization",client,id)
                _,messages=loctable.load_lang("en-us",path=local.path("res:/localizationfsd/localization_fsd_en-us.pickle"))
                expected=((str(k),escape(messages[k][0])) for k in sorted(messages))
                compare(rows(ROOT/"out"/f"semantic-localization-{id}"/"messages.tsv","#message_id\traw_text"),expected,"English raw messages")
            elif section=="dogma":
                id=uuid.uuid4().hex
                native(binary,"semantic-dogma",client,id)
                stage=ROOT/"out"/f"semantic-dogma-{id}"
                d=dogma.Dogma(local)
                # Compare every emitted definition and modifier table, not only
                # per-type values. Preserve exact field ordering from schemas.
                def field_value(v):
                    if v is None:
                        return ""
                    if isinstance(v,bool):
                        return str(int(v))
                    return escape(v) if isinstance(v,str) else str(v)
                for stem,filename in (("dogmaattributecategories","attribute_categories.tsv"),
                                      ("dogmaunits","units.tsv"),
                                      ("dogmaattributes","attributes.tsv"),
                                      ("dogmaeffects","effects.tsv")):
                    names=[name for name,off,kind,bit in dogma.SCHEMAS[stem]["fields"] if kind!="list"]
                    floats={i+1 for i,(name,off,kind,bit) in enumerate(
                        field for field in dogma.SCHEMAS[stem]["fields"] if field[2]!="list") if kind in ("f32","f64")}
                    def equal(a,b):
                        return len(a)==len(b) and all(float(x)==float(y) if i in floats and x and y else x==y for i,(x,y) in enumerate(zip(a,b)))
                    expected=((str(key),*(field_value(row[name]) for name in names)) for key,row in d.table(stem).rows())
                    compare(rows(stage/filename,"#key"+"\t"+"\t".join(names)),expected,stem,equal)
                mod_fields=[name for name,off,kind,bit in dogma.SCHEMAS["dogmaeffects"]["element"]["modifierInfo"]["fields"]]
                expected=((str(key),str(i),*(field_value(m[name]) for name in mod_fields))
                    for key,row in d.table("dogmaeffects").rows() for i,m in enumerate(row.get("modifierInfo") or []))
                compare(rows(stage/"modifiers.tsv","#effect_id\tordinal\tdomain\tfunc\treferenced_effect_id\tgroup_id\tmodified_attribute_id\tmodifying_attribute_id\toperation\tskill_type_id"),expected,"Dogma modifiers")
                compare(rows(stage/"type_attributes.tsv","#type_id\tattribute_id\tvalue"),typedogma_rows(d,"attrs"),"Type attributes",numbers)
                compare(rows(stage/"type_effects.tsv","#type_id\teffect_id\tis_default\tordinal"),typedogma_rows(d,"effects"),"Type effects")
                compare(rows(stage/"required_skills.tsv","#type_id\tskill_type_id\tlevel"),skill_rows(d),"Required skills")
            elif section=="types":
                import typedata
                id=uuid.uuid4().hex
                native(binary,"semantic-types",client,id)
                expected,_,_=typedata.extract(str(client),str(client.parent/"ResFiles"))
                path=ROOT/"out"/f"semantic-types-{id}"/"types"/"typedata.tsv"
                with path.open(encoding="utf-8") as stream:
                    compare(runtime_skill_rows(stream),runtime_skill_rows(expected.splitlines()),"Runtime types",type_equal)
            elif section=="skills":
                import skills
                id=uuid.uuid4().hex
                native(binary,"semantic-skills",client,id)
                expected,_=skills.extract(str(client),str(client.parent/"ResFiles"))
                path=ROOT/"out"/f"semantic-skills-{id}"/"types"/"skills.tsv"
                with path.open(encoding="utf-8") as stream:
                    compare(runtime_skill_rows(stream),runtime_skill_rows(expected.splitlines()),"Runtime skills",skill_equal)
            elif section=="economy":
                import content
                import content_econ as econ
                import content_lp as lp
                import content_salvage as salvage
                import content_mutators as mutators
                import content_wormholes as wh
                import content_pochven as pochven
                import content_proving as proving
                import content_geodes as geodes
                import content_police as police
                import content_explore as explore
                import content_facwar as fw
                import content_dailygoals as dg
                import content_store as store
                import content_conquest as conquest
                from types import SimpleNamespace
                id=uuid.uuid4().hex
                native(binary,"semantic-builtins",client,id)
                stage=ROOT/"out"/f"native-builtins-{id}"
                ctx=content.Ctx(SimpleNamespace(systems_list=None,client=str(client),resfiles=str(client.parent/"ResFiles")),str(stage))
                ctx._client=local
                # Independent reference algorithm over staged dependencies;
                # their individual source parity is a separate check.
                def price_equal(a,b):
                    return len(a)==len(b)==9 and a[0]==b[0] and a[2]==b[2] and a[4:8]==b[4:8] and all(
                        (x==y if not x or not y else math.isclose(float(x),float(y),rel_tol=1e-12,abs_tol=1e-9))
                        for x,y in ((a[1],b[1]),(a[3],b[3]),(a[8],b[8])))
                compare(rows(stage/"econ/prices.tsv","#"+"\t".join(econ.PRICES_HEADER)),
                        runtime_skill_rows(content.encode_row(r) for r in econ.derive(ctx)["econ/prices.tsv"]),
                        "Economy reference prices",price_equal)
                offers,_=lp.derive_offers(*lp.gather(ctx))
                compare(rows(stage/"agents/lp-offers.tsv","#"+"\t".join(lp.OFFERS_HEADER)),
                        runtime_skill_rows(content.encode_row(r) for r in offers),"LP offers")
                wrecks,yields=salvage.derive(*salvage.gather(ctx))
                compare(rows(stage/"salvage/wrecks.tsv","#"+"\t".join(salvage.WRECKS_HEADER)),
                        runtime_skill_rows(content.encode_row(r) for r in wrecks),"Salvage wrecks")
                compare(rows(stage/"salvage/yields.tsv","#"+"\t".join(salvage.YIELDS_HEADER)),
                        runtime_skill_rows(content.encode_row(r) for r in yields),"Salvage yields",
                        lambda a,b:a[:6]==b[:6] and math.isclose(float(a[6]),float(b[6]),rel_tol=1e-12))
                ranges,mappings=mutators.derive(fsd.rows(local,"dynamicitemattributes"))
                compare(rows(stage/"mutators/ranges.tsv","#"+"\t".join(mutators.RANGES_HEADER)),
                        runtime_skill_rows(content.encode_row(r) for r in ranges),"Mutator ranges",
                        lambda a,b:a[:2]==b[:2] and a[4:]==b[4:] and float(a[2])==float(b[2]) and float(a[3])==float(b[3]))
                compare(rows(stage/"mutators/mappings.tsv","#"+"\t".join(mutators.MAPPINGS_HEADER)),
                        runtime_skill_rows(content.encode_row(r) for r in mappings),"Mutator mappings")
                # Older generators return comments plus an unprefixed header.
                def compare_legacy_lines(rel,header,lines):
                    expected=(l for l in lines if l and not l.startswith("#") and l!=header)
                    compare(rows(stage/rel,"#"+header),runtime_skill_rows(expected),rel)
                sites,problems=wh._sites(ctx)
                if problems:
                    raise ValueError("Legacy wormhole site derivation refused")
                compare_legacy_lines("wormholes/sites.tsv",wh.SITES_HEADER,sites)
                compare_legacy_lines("wormholes/sleepers.tsv",wh.SLEEPER_HEADER,wh._derive(ctx))
                compare_legacy_lines(pochven.FILE,pochven.HEADER,pochven._derive(ctx))
                matches,rewards=proving.derive(fsd.rows(local,"pvpfilamentmatchtypes"))
                compare(rows(stage/proving.TYPES_FILE,"#"+"\t".join(proving.TYPES_HEADER)),
                        runtime_skill_rows(content.encode_row(r) for r in matches),proving.TYPES_FILE)
                compare(rows(stage/proving.REWARDS_FILE,"#"+"\t".join(proving.REWARDS_HEADER)),
                        runtime_skill_rows(content.encode_row(r) for r in rewards),proving.REWARDS_FILE)
                picked,candidates,problems=geodes._derive(ctx)
                if problems:
                    raise ValueError("Legacy geode picks refused")
                compare(rows(stage/"mining/geodes.tsv","#"+"\t".join(geodes.GEODES_HEADER)),
                        runtime_skill_rows(content.encode_row(r) for r in picked),"Geode picks")
                compare(rows(stage/"mining/geode-candidates.tsv","#"+"\t".join(geodes.CANDIDATES_HEADER)),
                        runtime_skill_rows(content.encode_row(r) for r in candidates),"Geode candidates",
                        lambda a,b:a[:3]==b[:3] and float(a[3])==float(b[3]))
                typedata=list(content.read_rows(ctx.path("types/typedata.tsv")))
                compare(rows(stage/"npc/police.tsv","#"+"\t".join(police.HEADER)),
                        runtime_skill_rows(content.encode_row(r) for r in police.derive(typedata)),"Police forces")
                compare(rows(stage/"npc/concord.tsv","#"+"\t".join(police.HEADER_ROLES)),
                        runtime_skill_rows(content.encode_row(r) for r in police.derive_roles(typedata)),"CONCORD roles")
                compare(rows(stage/"explore/loot.tsv","#"+"\t".join(explore.LOOT_HEADER)),
                        runtime_skill_rows(content.encode_row(r) for r in explore.derive_loot(*explore.gather(ctx))),
                        "Exploration loot",lambda a,b:a[:7]==b[:7] and math.isclose(float(a[7]),float(b[7]),rel_tol=1e-12))
                compare(rows(stage/"explore/site-loot.tsv","#"+"\t".join(explore.SITE_LOOT_HEADER)),
                        runtime_skill_rows(content.encode_row(r) for r in explore.derive_site_loot(*explore.gather_sites(ctx))),"Exploration site loot")
                for rel,header,expected in [
                    ("facwar/systems.tsv",fw.HEADER,fw._derive(ctx)),
                    ("facwar/scoreboards.tsv",fw.SCOREBOARD_HEADER,fw._scoreboards(fw._components(ctx))),
                    ("facwar/capture_points.tsv",fw.CAPTURE_HEADER,fw._capture_points(fw._components(ctx)))]:
                    records,problems=expected
                    if problems:
                        raise ValueError("Legacy FW derivation refused")
                    compare(rows(stage/rel,"#"+"\t".join(header)),runtime_skill_rows(content.encode_row(r) for r in records),rel)
                compare(rows(stage/"dailygoals/goals.tsv","#"+"\t".join(dg.BUNDLE_HEADER)),
                        runtime_skill_rows(content.encode_row(r) for r in dg._derive(ctx)),"Daily goals")
                catalogue,storetypes,problems=store._derive(ctx)
                if problems:
                    raise ValueError("Legacy store derivation refused")
                compare(rows(stage/"store/catalogue.tsv","#"+"\t".join(store.CATALOGUE_HEADER)),
                        runtime_skill_rows(content.encode_row(r) for r in catalogue),"Store catalogue")
                compare(rows(stage/"store/types.tsv","#"+"\t".join(store.TYPES_HEADER)),
                        runtime_skill_rows(content.encode_row(r) for r in storetypes),"Store types",
                        lambda a,b:a[:4]==b[:4] and float(a[4])==float(b[4]) and a[5:]==b[5:])
                max_lp=fw._max_lp()
                if max_lp is None or max_lp[1]:
                    raise ValueError("Legacy FW maximum LP source unavailable or refused")
                compare(rows(stage/"facwar/max_lp.tsv","#"+"\t".join(fw.MAX_LP_HEADER)),
                        runtime_skill_rows(content.encode_row(r) for r in max_lp[0]),"Faction warfare maximum LP")
                files,_notes=conquest._derive(ctx)
                for rel,(header,records) in files.items():
                    equal=(lambda a,b:a==b)
                    if rel=="conquest/emitters.tsv":
                        equal=lambda a,b:a[:8]==b[:8] and float(a[8])==float(b[8])
                    elif rel=="conquest/traders.tsv":
                        equal=lambda a,b:a[:4]==b[:4] and all(float(x)==float(y) for x,y in zip(a[4:],b[4:]))
                    compare(rows(stage/rel,"#"+"\t".join(header)),
                            runtime_skill_rows(content.encode_row(r) for r in records),rel,equal)
            elif section=="npc-stations":
                import content
                import content_npc as npc
                import content_npc_regions as regions
                import content_econ as econ
                from types import SimpleNamespace
                id=uuid.uuid4().hex
                native(binary,"semantic-npc-stations",client,id)
                stage=ROOT/"out"/f"semantic-npc-stations-{id}"
                ctx=content.Ctx(SimpleNamespace(systems_list=None,client=str(client),resfiles=str(client.parent/"ResFiles")),str(stage))
                ctx._client=local
                selected={"npc/corporations.tsv","npc/components.tsv","npc/reactive-spawn.tsv","npc/bounty.tsv","npc/factions.tsv","npc/types.tsv"}
                expected=[(rel,header,records) for rel,header,records,_ in npc.section(ctx) if rel in selected]
                # Compare regional writers against the established pure rules,
                # not against previously staged native outputs.
                rf,rc,rd,rr,rs,rst,pset,home,hq=regions._inputs(ctx)
                table=regions.region_pirates(rr,rs,rst,pset,home,hq)
                if os.path.isfile(regions.OVERRIDES):
                    with open(regions.OVERRIDES,encoding="utf-8") as stream:
                        overrides,_=regions.parse_overrides(stream)
                    regions.apply_overrides(table,overrides)
                expected.extend([("npc/regions.tsv",regions.REGIONS_HEADER,regions.region_rows(table)),
                                 ("npc/home-pirate.tsv",regions.HOME_HEADER,sorted(home.items())),
                                 ("npc/trades.tsv",regions.TRADES_HEADER,regions.trade_rows(rc))])
                # Build the independent loot inputs from legacy-generated NPC
                # profiles, not the native profile files under test.
                import tempfile
                with tempfile.TemporaryDirectory(prefix="offline-npc-parity-") as temp:
                    refctx=content.Ctx(ctx.args,temp)
                    refctx._client=local
                    refctx._cache=ctx._cache
                    Path(temp,"npc").mkdir()
                    for rel,header,records,_ in npc.section(refctx):
                        if rel in ("npc/factions.tsv","npc/types.tsv"):
                            with open(Path(temp,rel),"w",encoding="utf-8",newline="\n") as stream:
                                stream.write("#"+"\t".join(header)+"\n")
                                for row in records:
                                    stream.write(content.encode_row(row)+"\n")
                    expected.append(("npc/loot.tsv",regions.LOOT_HEADER,regions._loot(refctx)))
                ops=fsd.rows(local,"stationoperations")
                expected.append(("stations/operations.tsv",econ.OPERATIONS_HEADER,econ.operation_rows(ops)))
                data=econ.gather(ctx)
                expected.append(("stations/stations.tsv",econ.STATIONS_HEADER,econ.station_rows(data["stations"],data["region_of"],ops)))
                for rel,header,records in expected:
                    cols={"npc/corporations.tsv":{6,7},"npc/reactive-spawn.tsv":{7,8},"npc/bounty.tsv":{1},"npc/regions.tsv":{2},"npc/trades.tsv":{2},"stations/operations.tsv":{4,5},"stations/stations.tsv":{6,7}}.get(rel,set())
                    def eq(a,b):
                        if rel=="npc/regions.tsv":
                            return len(a)==len(b)==4 and a[:2]==b[:2] and a[3]==b[3] and math.isclose(float(a[2]),float(b[2]),rel_tol=1e-12,abs_tol=1e-12)
                        if rel=="npc/factions.tsv":
                            return len(a)==len(b)==20 and a[:8]==b[:8] and content.decode_list(a[8],float)==content.decode_list(b[8],float) and a[9:]==b[9:]
                        if rel=="npc/bounty.tsv":
                            return len(a)==len(b)==3 and a[0]==b[0] and float(a[1])==float(b[1]) and content.decode_map(a[2])==content.decode_map(b[2])
                        return len(a)==len(b) and all(float(x)==float(y) if i in cols and x and y else x==y for i,(x,y) in enumerate(zip(a,b)))
                    compare(rows(stage/rel,"#"+"\t".join(header)),runtime_skill_rows(content.encode_row(row) for row in records),rel,eq)
            elif section=="dungeon-geometry":
                import content
                import content_dungeons as cd
                id=uuid.uuid4().hex
                native(binary,"semantic-dungeon-geometry",client,id)
                stage=ROOT/"out"/f"semantic-dungeon-geometry-{id}"
                files=cd.dungeon_files(fsd.rows(local,"dungeons"))
                expected=[
                    ("dungeons/dungeons.tsv",cd.H_DUNGEONS,files["dungeons"]),
                    ("dungeons/rooms.tsv",cd.H_ROOMS,files["rooms"]),
                    ("dungeons/objects.tsv",cd.H_OBJECTS,files["objects"]),
                    ("dungeons/gates.tsv",cd.H_GATES,files["gates"]),
                    ("dungeons/spawns.tsv",cd.H_SPAWNS,files["spawns"]),
                    ("dungeons/archetypes.tsv",cd.H_ARCHETYPES,cd.archetype_rows(fsd.rows(local,"archetypes"))),
                    ("dungeons/agents-in-space.tsv",cd.H_AGENTS,cd.agent_rows(fsd.rows(local,"agentsinspace")))
                ]
                for rel,header,records in expected:
                    cols={"dungeons/objects.tsv":set(range(4,11)),"dungeons/spawns.tsv":{13,14,15}}.get(rel,set())
                    def eq(a,b):
                        return len(a)==len(b) and all(
                            float(x)==float(y) if i in cols and x and y else x==y
                            for i,(x,y) in enumerate(zip(a,b)))
                    compare(rows(stage/rel,"#"+"\t".join(header)),
                            runtime_skill_rows(content.encode_row(row) for row in records),rel,eq)
            elif section=="dungeon-resources":
                import content
                import content_dungeons as cd
                from types import SimpleNamespace
                id=uuid.uuid4().hex
                native(binary,"semantic-dungeon-resources",client,id)
                stage=ROOT/"out"/f"semantic-dungeon-resources-{id}"
                ctx=content.Ctx(SimpleNamespace(systems_list=None,client=str(client),resfiles=str(client.parent/"ResFiles")),str(stage))
                ctx._client=local
                bands=cd.type_bands(ctx.load(cd.BELT_ROCKS),cd.belt_bands(ctx))
                for rel,header,records in (
                    ("dungeons/resources.tsv",cd.H_RESOURCES,cd.resource_rows(cd._resource_tables(ctx),bands)),
                    ("dungeons/room-rocks.tsv",cd.H_ROOM_ROCKS,cd.room_rock_rows(ctx.load(cd.ROOM_ROCKS)))):
                    compare(rows(stage/rel,"#"+"\t".join(header)),
                            runtime_skill_rows(content.encode_row(row) for row in records),rel)
            elif section=="catalogue":
                import content
                import content_types as ct
                import content_agents as ca
                from types import SimpleNamespace
                id=uuid.uuid4().hex
                native(binary,"semantic-catalogue",client,id)
                stage=ROOT/"out"/f"semantic-catalogue-{id}"
                import content_lp as lp
                import content
                compare(rows(stage/"cosmetics/ship-licences.tsv","#"+"\t".join(lp.LICENCES_HEADER)),
                        runtime_skill_rows(content.encode_row(r) for r in lp.licence_rows(fsd.rows(local,"shipcosmeticlicenses"))),
                        "cosmetics/ship-licences.tsv")
                ctx=content.Ctx(SimpleNamespace(systems_list=None,client=str(client),resfiles=str(client.parent/"ResFiles")),str(stage))
                ctx._client=local
                expected=[(rel,records) for rel,_,records,_ in ct.section(ctx)]
                read=lambda stem:fsd.rows(local,stem)
                expected.extend([
                    ("agents/agents.tsv",ca.agent_rows(read("npccharacters"),{int(k):v.get("factionID") for k,v in read("npccorporations").items()},ca.station_systems(ctx.load(content.SSC)))),
                    ("agents/schools.tsv",ca.school_rows(read("schools"),read("schoolmap"))),
                    ("agents/races.tsv",ca.race_rows(read("races"))),
                    ("agents/bloodlines.tsv",ca.bloodline_rows(read("bloodlines"))),
                    ("agents/epic-arcs.tsv",ca.epic_arc_rows(read("epicarcs")))
                ])
                missions=read("missions")
                volumes={int(k):float(v["volume"]) for k,v in read("types").items() if v.get("volume") is not None}
                canon,_=ca.canonical_name_ids(missions,ctx.text)
                expected.extend([
                    ("agents/missions.tsv",ca.mission_rows(missions,read("dungeons"),volumes,canon,ctx.text)),
                    ("agents/mission-messages.tsv",ca.message_rows(missions))
                ])
                for rel,records in expected:
                    def eq(a,b):
                        if len(a)!=len(b):
                            return False
                        for i,(x,y) in enumerate(zip(a,b)):
                            if rel=="agents/missions.tsv" and i==30:
                                def mp(s):
                                    return {k:float(v) for k,v in (e.split("=") for e in s.split(";") if e)}
                                if mp(x)!=mp(y):
                                    return False
                            elif x and y and ((rel=="types/market.tsv" and i==4) or (rel=="agents/missions.tsv" and i==11)):
                                if float(x)!=float(y):
                                    return False
                            elif x!=y:
                                return False
                        return True
                    with (stage/rel).open(encoding="utf-8") as stream:
                        compare(runtime_skill_rows(stream),runtime_skill_rows(content.encode_row(r) for r in records),rel,eq)
            elif section=="industry":
                import content
                import content_econ as econ
                from types import SimpleNamespace
                id=uuid.uuid4().hex
                native(binary,"semantic-industry",client,id)
                stage=ROOT/"out"/f"semantic-industry-{id}"
                ctx=content.Ctx(SimpleNamespace(systems_list=None,client=str(client),resfiles=str(client.parent/"ResFiles")),str(stage))
                ctx._client=local
                expected=[]
                for s in content.discover():
                    if s.name in ("fighters","dbuffs"):
                        expected.extend(s.section(ctx))
                for stem,rel,derive in (
                    ("blueprints","industry/blueprints.tsv",econ.blueprint_rows),
                    ("industry_activity_modifier_sources","industry/modifier-sources.tsv",econ.modifier_source_rows),
                    ("industry_activity_target_filters","industry/target-filters.tsv",econ.target_filter_rows)):
                    data={int(k):v for k,v in fsd.sqlite_rows(local.path("res:/staticdata/"+stem+".static"))}
                    expected.append((rel,(),derive(data),()))
                if len(expected)!=7:
                    raise ValueError("Industry projection inventory mismatch")
                nums={"fighters/slots.tsv":{3,5},"industry/blueprints.tsv":{5}}
                for rel,header,records,_sources in expected:
                    cols=nums.get(rel,set())
                    def eq(a,b):
                        return len(a)==len(b) and all(float(x)==float(y) if i in cols and x and y else x==y for i,(x,y) in enumerate(zip(a,b)))
                    with (stage/rel).open(encoding="utf-8") as stream:
                        compare(runtime_skill_rows(stream),runtime_skill_rows(content.encode_row(r) for r in records),rel,eq)
            elif section=="extensions":
                import content
                from types import SimpleNamespace
                id=uuid.uuid4().hex
                native(binary,"semantic-extensions",client,id)
                stage=ROOT/"out"/f"semantic-extensions-{id}"
                ctx=content.Ctx(SimpleNamespace(systems_list=None,client=str(client),resfiles=str(client.parent/"ResFiles")),str(stage))
                ctx._client=local
                selected=[s for s in content.discover() if s.name in ("wallet","deploy","moon","skins")]
                if len(selected)!=4:
                    raise ValueError("Registered section inventory mismatch")
                nums={"deploy/units.tsv":set(range(1,13)),"deploy/injectors.tsv":{4},"moon/beacons.tsv":{2,3,4},"moon/metenox.tsv":{1,3,4},"skins/licenses.tsv":{5}}
                for s in selected:
                    for rel,header,records,_sources in s.section(ctx):
                        expected=(content.encode_row(r) for r in records)
                        cols=nums.get(rel,set())
                        def eq(a,b):
                            return len(a)==len(b) and all(float(x)==float(y) if i in cols and x and y else x==y for i,(x,y) in enumerate(zip(a,b)))
                        with (stage/rel).open(encoding="utf-8") as stream:
                            compare(runtime_skill_rows(stream),runtime_skill_rows(expected),rel,eq)
            elif section in ("belts","planets"):
                import content
                from types import SimpleNamespace
                id=uuid.uuid4().hex
                native(binary,"semantic-"+section,client,id)
                stage=ROOT/"out"/f"semantic-{section}-{id}"
                ctx=content.Ctx(SimpleNamespace(systems_list=None,client=str(client),resfiles=str(client.parent/"ResFiles")),str(stage))
                ctx._client=local
                sections=content.section_belts(ctx) if section=="belts" else content.section_planets(ctx)
                for rel,header,records,_sources in sections:
                    expected=(content.encode_row(r) for r in records) if header is not None else iter(records)
                    def eq(a,b):
                        if len(a)!=len(b) or not a:
                            return False
                        if section=="belts":
                            return a[:5]==b[:5] and all(float(x)==float(y) for x,y in zip(a[5:],b[5:]))
                        if a[0]!=b[0]:
                            return False
                        nums={"pintype":{3,4},"itemtype":{4,5},"taxmult":{2},"customsoffice":{2,3,4}}.get(a[0],set())
                        maps={"pintype":{6},"resource":{2}}.get(a[0],set())
                        def m(s):
                            return {k:float(v) for k,v in (x.split("=") for x in s.split(";") if x)}
                        return all(float(x)==float(y) if i in nums else m(x)==m(y) if i in maps else x==y for i,(x,y) in enumerate(zip(a,b)))
                    with (stage/rel).open(encoding="utf-8") as stream:
                        compare(runtime_skill_rows(stream),runtime_skill_rows(expected),rel,eq)
            elif section=="universe":
                import content
                from types import SimpleNamespace
                id=uuid.uuid4().hex
                native(binary,"semantic-universe",client,id)
                stage=ROOT/"out"/f"semantic-universe-{id}"
                ctx=content.Ctx(SimpleNamespace(systems_list=None,client=str(client),resfiles=str(client.parent/"ResFiles")),str(stage))
                ctx._client=local
                numeric={"systems.tsv":{5,15},"centers.tsv":{2,3,4},"system-effects.tsv":{4,5,6},"celestials.tsv":{3,4,5,6},"dock-locators.tsv":{5,6,7,8,9,10}}
                for rel,header,records,_sources in content.section_universe(ctx):
                    filename=Path(rel).name
                    expected=(content.encode_row(r) for r in records) if header is not None else iter(records)
                    cols=numeric.get(filename,set())
                    def eq(a,b):
                        if len(a)!=len(b):
                            return False
                        return all(float(x)==float(y) if i in cols and x and y and a[0]!="#system" else x==y for i,(x,y) in enumerate(zip(a,b)))
                    with (stage/rel).open(encoding="utf-8") as stream:
                        if filename=="celestials.tsv":
                            def celestial_rows(lines):
                                return (tuple(s.rstrip("\r\n").split("\t")) for s in lines if s.startswith("#system\t") or (s.strip() and not s.startswith("#")))
                            compare(celestial_rows(stream),celestial_rows(expected),filename,eq)
                        else:
                            compare(runtime_skill_rows(stream),runtime_skill_rows(expected),filename,eq)
            elif section=="classic-more":
                id=uuid.uuid4().hex
                native(binary,"semantic-classic-more",client,id)
                stage=ROOT/"out"/f"semantic-classic-more-{id}"
                def plain(value):
                    value=value.unwrap(depth=48) if hasattr(value,"unwrap") else value
                    return json.loads(json.dumps(value,ensure_ascii=False,allow_nan=False))
                for stem in ("jumps","dialogs","factionsowningsolarsystems"):
                    table=local.load("res:/staticdata/"+stem+".static")
                    entries=table.items() if hasattr(table,"items") else enumerate(table)
                    compare(classic_actual(stage/(stem+".jsonl")),([k,plain(v)] for k,v in entries),stem,same_json)
                    path=stage/(stem+".secondary.jsonl")
                    secondary=getattr(table,"secondary",{})
                    if secondary:
                        expected=([name,k,plain(v)] for name,index in sorted(secondary.items()) for k,v in index.items())
                        compare(classic_actual(path),expected,stem+" secondary",same_json)
                    elif path.exists() and list(classic_actual(path)):
                        raise ValueError("Unexpected secondary rows")
            elif section=="classic":
                id=uuid.uuid4().hex
                native(binary,"semantic-classic",client,id)
                stage=ROOT/"out"/f"semantic-classic-{id}"
                for stem in ("asteroidcountbytypeidbeltid","solarsystemcontent","regions","constellations","systems"):
                    compare(classic_actual(stage/(stem+".jsonl")),classic_rows(local,"res:/staticdata/"+stem+".static"),stem,same_json)
        except Exception as exc:
            failed+=1
            # Legacy decoder exceptions may contain data. Never emit them.
            print(f"FAIL: {section} ({type(exc).__name__}); use individual launcher action to inspect locally.",flush=True)
    print(f"Qualification: {len(checks)-failed}/{len(checks)} selected checks passed. Live restore, gameplay and fresh content publication are separate.")
    return int(failed!=0)

if __name__=="__main__":
    raise SystemExit(main())

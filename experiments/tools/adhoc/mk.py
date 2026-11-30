import json,copy
S='target/adhoc/rev/'
b=json.load(open('examples/snare_14x5_5_roll.json'))
b['performance']=[{"time_s":t,"type":"strike","position_normalized":[0.0,0.3],"speed_m_s":v} for t,v in((.1,5.),(.7,5.),(1.3,1.),(1.9,8.))]
b['render']['duration_s']=2.5
for n,T,m in(('base',5,3e-3),('t10',10,3e-3)):
    c=copy.deepcopy(b);c['instrument']['strainer'].update(wire_tension_n=float(T),wire_density_kg_m=m);json.dump(c,open(S+n+'.json','w'))

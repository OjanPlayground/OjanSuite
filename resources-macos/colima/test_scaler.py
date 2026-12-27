import unittest
from scaler import plan
class Test(unittest.TestCase):
 def test_up(self):
    s={}
    self.assertIsNone(plan(2,1880,1530,s,10000))
    self.assertEqual(plan(2,1880,1530,s,10060),4)
    self.assertEqual(plan(4,3900,3800,{},10000),6)
    self.assertIsNone(plan(6,5900,5700,{},10000))
 def test_down(self):
    for used,goal in [(900,2),(1800,4),(2800,None)]:
        s={}
        for t in range(10000,10900,60):
            self.assertIsNone(plan(6,5900,used,s,t))
        self.assertEqual(plan(6,5900,used,s,10900),goal)
 def test_cooldown(self):
    self.assertIsNone(plan(2,1880,1800,{'last':9900},10000))
    self.assertIsNone(plan(4,3900,800,{'low':8500,'sample':9500},10000))
    self.assertIsNone(plan(4,1900,1800,{},10000))

class MonitorMode(unittest.TestCase):
 def test_monitor_still_samples_without_restart(self):
    import tempfile, pathlib, json, scaler
    from unittest.mock import patch
    with tempfile.TemporaryDirectory() as folder:
        base=pathlib.Path(folder)
        (base/'monitor-only').touch()
        with patch.multiple(scaler,BASE=base,STATE=base/'state.json',PLIST=base,PENDING=base/'pending.json'), \
             patch.object(scaler,'loaded',return_value=True),patch.object(scaler,'memory',return_value=(1900,1810)), \
             patch.object(scaler,'size',return_value=2),patch.object(scaler,'containers') as containers:
            scaler.main()
            self.assertEqual(json.loads(scaler.STATE.read_text())['used_mib'],1810)
            containers.assert_not_called()

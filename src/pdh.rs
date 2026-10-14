//! Minimal PDH wrapper. English counter paths keep it independent of the
//! Windows display language.

use windows_sys::Win32::System::Performance::{
    PDH_FMT_COUNTERVALUE, PDH_FMT_COUNTERVALUE_ITEM_W, PDH_HCOUNTER, PDH_HQUERY, PdhAddEnglishCounterW,
    PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW, PdhGetFormattedCounterValue,
    PdhOpenQueryW,
};

const PDH_FMT_DOUBLE: u32 = 0x0000_0200;
const PDH_FMT_NOCAP100: u32 = 0x0000_8000;
const PDH_MORE_DATA: u32 = 0x8000_07D2;
const PDH_CSTATUS_VALID_DATA: u32 = 0;
const PDH_CSTATUS_NEW_DATA: u32 = 1;

pub struct Query(PDH_HQUERY);
pub struct Counter(PDH_HCOUNTER);

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

fn valid(status: u32) -> bool {
    status == PDH_CSTATUS_VALID_DATA || status == PDH_CSTATUS_NEW_DATA
}

impl Query {
    pub fn new() -> Option<Self> {
        let mut h: PDH_HQUERY = unsafe { core::mem::zeroed() };
        let rc = unsafe { PdhOpenQueryW(core::ptr::null(), 0, &mut h) };
        (rc == 0).then_some(Query(h))
    }

    pub fn add(&self, path: &str) -> Option<Counter> {
        let mut c: PDH_HCOUNTER = unsafe { core::mem::zeroed() };
        let p = wide(path);
        let rc = unsafe { PdhAddEnglishCounterW(self.0, p.as_ptr(), 0, &mut c) };
        (rc == 0).then_some(Counter(c))
    }

    pub fn collect(&self) {
        unsafe { PdhCollectQueryData(self.0) };
    }
}

impl Drop for Query {
    fn drop(&mut self) {
        unsafe { PdhCloseQuery(self.0) };
    }
}

impl Counter {
    /// Single value; `None` until two samples exist for rate counters.
    pub fn value(&self) -> Option<f64> {
        let mut v: PDH_FMT_COUNTERVALUE = unsafe { core::mem::zeroed() };
        let rc = unsafe {
            PdhGetFormattedCounterValue(self.0, PDH_FMT_DOUBLE, core::ptr::null_mut(), &mut v)
        };
        (rc == 0 && valid(v.CStatus)).then(|| unsafe { v.Anonymous.doubleValue })
    }

    /// All instances of a wildcard counter as (instance name, value).
    pub fn array(&self, buf: &mut Vec<u64>) -> Vec<(String, f64)> {
        let mut out = Vec::new();
        let mut size = 0u32;
        let mut count = 0u32;
        let rc = unsafe {
            PdhGetFormattedCounterArrayW(
                self.0,
                PDH_FMT_DOUBLE | PDH_FMT_NOCAP100,
                &mut size,
                &mut count,
                core::ptr::null_mut(),
            )
        };
        if rc != PDH_MORE_DATA || size == 0 {
            return out;
        }
        if buf.len() * 8 < size as usize {
            buf.resize(size as usize / 8 + 1, 0);
        }
        let items = buf.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
        let rc = unsafe {
            PdhGetFormattedCounterArrayW(self.0, PDH_FMT_DOUBLE | PDH_FMT_NOCAP100, &mut size, &mut count, items)
        };
        if rc != 0 {
            return out;
        }
        out.reserve(count as usize);
        for i in 0..count as usize {
            let item = unsafe { &*items.add(i) };
            if !valid(item.FmtValue.CStatus) || item.szName.is_null() {
                continue;
            }
            let name = unsafe {
                let mut len = 0;
                while *item.szName.add(len) != 0 {
                    len += 1;
                }
                String::from_utf16_lossy(core::slice::from_raw_parts(item.szName, len))
            };
            out.push((name, unsafe { item.FmtValue.Anonymous.doubleValue }));
        }
        out
    }
}

pub(super) fn nav_width(width: i32, open: Option<bool>) -> i32 {
    match (open,width) {
        (Some(true),_) => 232,
        (_,..640) => 0,
        (Some(false),_) | (_,640..900) => 68,
        (_,900..1200) => 200,
        _ => 232,
    }
}

// Adjacent switches share one line. Other controls retain their own row.
pub(super) fn pair_switches(heights: &mut [i32], eligible: impl Fn(usize)->bool) {
    let mut i=0;
    while i+1<heights.len() {
        if eligible(i) && eligible(i+1) {
            heights[i]=0;
            i+=2;
        } else { i+=1; }
    }
}
pub(super) fn line_bottom(tops:&[i32],i:usize)->i32 {
    if tops[i]==tops[i+1] { tops[i+2] } else { tops[i+1] }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sections_and_pairs(){
        for (width,side) in [(639,0),(640,68),(899,68),(900,200),(1199,200),(1200,232)] {
            assert_eq!(nav_width(width,None),side);
            assert_eq!(nav_width(width,Some(true)),232);
        }
        let mut h=[48;6];
        pair_switches(&mut h,|i|i!=3);
        assert_eq!(h,[0,48,48,48,0,48]);
        let tops=[0,0,48,96,144,144,192];
        assert_eq!(line_bottom(&tops,0),48);
        assert_eq!(line_bottom(&tops,4),line_bottom(&tops,5));
    }
}

package com.nirapad.citizen

/** Verified advisories with source and timestamp. Citizen reports never change index/hazard/alerts. */
class Advisories {
    fun canAffectIndex(): Boolean = false
    fun canAffectHazard(): Boolean = false
    fun canAffectAlert(): Boolean = false
}
